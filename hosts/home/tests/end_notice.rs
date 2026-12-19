//! Row m3-end-reports-a-refused-reply: `hook end` through the real `oneiron` program, against a
//! host on a scratch vault with a synthetic person. Every post goes through a local relay to the
//! real door. The relay can land another end before a chosen post (so the door itself refuses a
//! continuation), or lose or change an answer after the door committed the post. For an injected
//! Gate refusal, such as a race between two commits no test can time, the relay answers without
//! forwarding the call. The storage scan and link refusals are the door's own.
//! The value the secret scan refuses is generated here.
use host_node::{door, hook};
use proofs_host::Machine;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const SECRET_REFUSED: &str = "secret.content_holds_a_secret";
const LINK_REFUSED: &str = "talk.link_refused";
const STALE: &str = "gate.stale";
const LOSS: &str = "its end is not kept";

/// Include a marker in the explanation to catch hooks that echo the door's error text.
fn refusal(id: &Value, word: &str) -> Value {
    let why = "cannot keep reply-marker";
    let message = format!("refused ({word}): {why}");
    let data = json!({"word": word, "why": why, "receipt": null});
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": 1, "message": message, "data": data}})
}

fn program() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_oneiron"));
    cmd.env_clear();
    cmd
}

/// A value of a pattern the secret scan refuses, made here and never written to a file.
fn scan_fixture() -> String {
    format!("sk-{}", "Ab37".repeat(12))
}

struct Vault {
    machine: Machine,
    host: Child,
    door: PathBuf,
    place: String,
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

impl Vault {
    fn new() -> Self {
        let machine = Machine::new();
        let door = door::door_in(&machine.keys());
        let made = program()
            .arg("make")
            .arg(machine.data())
            .arg(machine.keys())
            .args(["--first-person", "Test Gardener"])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let host = program()
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut vault = Self {
            machine,
            host,
            door,
            place: String::new(),
        };
        let since = Instant::now();
        while UnixStream::connect(&vault.door).is_err() {
            assert!(vault.host.try_wait().unwrap().is_none());
            assert!(since.elapsed() < Duration::from_secs(30));
            thread::sleep(Duration::from_millis(20));
        }
        vault.done(&["install", "notes"]);
        vault.done(&["install", "talk"]);
        vault
    }

    fn done(&self, args: &[&str]) -> Value {
        let out = program()
            .env(door::DOOR_VAR, &self.door)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(answer["answer"], "done", "{answer}");
        answer["output"].clone()
    }

    /// The room's turns, newest first, each read whole.
    fn turns(&self, room: &str) -> Vec<Value> {
        let args = json!({"room":room,"after":null,"rows":8,"order":"NewestFirst"});
        let place = self.place.as_str();
        let page = self.done(&[
            "call",
            "talk.read.room",
            "--place",
            place,
            &args.to_string(),
        ]);
        page["turns"].as_array().unwrap().clone()
    }

    fn hook(&self, door: &Path, room: &str, session: &str, event: &str, input: &str) -> Output {
        self.hook_as(door, room, session, event, input, "")
    }

    /// A hook as the seat's harness runs it; `model` goes into the seat's stamp of an end.
    fn hook_as(
        &self,
        door: &Path,
        room: &str,
        session: &str,
        event: &str,
        input: &str,
        model: &str,
    ) -> Output {
        let place = self.place.as_str();
        let mut child = program()
            .env(door::DOOR_VAR, door)
            .env("ONEIRON_MODEL", model)
            .args([
                "hook",
                event,
                "--place",
                place,
                "--room",
                room,
                "--session",
                session,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
        drop(stdin);
        child.wait_with_output().unwrap()
    }

    /// The next start of `session`: what it shows the seat (it opens a turn of its own).
    fn start(&self, room: &str, session: &str) -> String {
        let out = self.hook(&self.door, room, session, "start", "plant beans");
        assert_eq!(out.status.code(), Some(0));
        assert!(out.stderr.is_empty(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    /// A new room, at a place of its own (a place holds one room): the place of what follows.
    fn room(&mut self) -> String {
        let place = program().arg("id").output().unwrap();
        assert!(place.status.success(), "{place:?}");
        self.place = String::from_utf8(place.stdout).unwrap().trim().to_owned();
        let place = self.place.as_str();
        let id = self.done(&["call", "scope.make_room", "--place", place, "null"]);
        id.as_str().unwrap().to_owned()
    }

    /// A new room with ONE turn, the Incomplete opening of the session `garden`.
    fn opening(&mut self) -> (String, Value) {
        let room = self.room();
        self.start(&room, "garden");
        let mut turns = self.turns(&room);
        assert_eq!(turns.len(), 1);
        let open = turns.pop().unwrap();
        assert_eq!(open["end"], "Incomplete");
        (room, open)
    }

    /// One `hook end` of `session`, every request of it through the relay.
    fn end(&self, room: &str, session: &str, input: &str, relay: Relay<'_>) -> End {
        let path = self.machine.folder().join("relay");
        let listener = UnixListener::bind(&path).unwrap();
        let mut posts = Vec::new();
        let output = thread::scope(|scope| {
            let client = scope.spawn(|| {
                let out = self.hook_as(&path, room, session, "end", input, relay.model);
                UnixStream::connect(&path).unwrap(); // an empty connection ends the relay
                out
            });
            for socket in listener.incoming() {
                let mut socket = socket.unwrap();
                let mut line = String::new();
                if BufReader::new(&socket).read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let request: Value = serde_json::from_str(&line).unwrap();
                let params = &request["params"];
                let post = params["verb"] == "talk.turn.post";
                if post && relay.close_before == Some(posts.len() + 1) {
                    // The same session's other end completes the opening first.
                    let other = self.hook(&self.door, room, session, "end", "earlier answer");
                    assert!(other.stdout.starts_with(b"kept turn "), "{other:?}");
                }
                let method = request["method"].as_str().unwrap();
                let mut reply = match relay.refuse(&params["verb"], posts.len()) {
                    Some(word) => refusal(&request["id"], word),
                    None => door::ask(&self.door, method, params).unwrap(),
                };
                if post {
                    let target = params["args"]["placing"]["continues"].clone();
                    posts.push((target, reply["error"]["data"]["word"].clone()));
                    if !relay.forward(&mut reply) {
                        continue; // the answer is lost: the hook reads the closed path
                    }
                }
                writeln!(socket, "{reply}").unwrap();
            }
            client.join().unwrap()
        });
        std::fs::remove_file(path).unwrap();
        // Fail-open: an end never blocks its harness.
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        End {
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
            posts,
        }
    }
}

#[derive(Default)]
struct Relay<'a> {
    /// Before this post (from 1), the same session's other end completes the opening.
    close_before: Option<usize>,
    /// Refuse the first post with this word, without sending it to the door.
    refuse_first: Option<&'a str>,
    refuse_read: bool,
    /// The seat's model, as the end stamps it.
    model: &'a str,
    /// What becomes of a post's answer once the door said done.
    after_commit: AfterCommit,
}

#[derive(Default)]
enum AfterCommit {
    #[default]
    Forward,
    Drop,
    Replace(Value),
}

impl Relay<'_> {
    fn refuse(&self, verb: &Value, posts: usize) -> Option<&str> {
        match verb.as_str()? {
            "talk.turn.post" if posts == 0 => self.refuse_first,
            "talk.read.room" if self.refuse_read => Some("gate.not_available_here"),
            _ => None,
        }
    }

    fn forward(&self, reply: &mut Value) -> bool {
        if reply["result"]["answer"] != "done" {
            return true;
        }
        match &self.after_commit {
            AfterCommit::Forward => true,
            AfterCommit::Drop => false,
            AfterCommit::Replace(other) => {
                *reply = other.clone();
                true
            }
        }
    }
}

struct End {
    stdout: String,
    stderr: String,
    /// Each post: (the turn it continued, the door's refusal word); null for a turn of its own,
    /// and for a post the door did not refuse.
    posts: Vec<(Value, Value)>,
}

impl End {
    /// Stdout is the end's word alone, and stderr holds no word of what was refused.
    fn refused(&self, refused: &[&str]) {
        assert_eq!(self.stdout, format!("{}\n", hook::NOT_KEPT_WHOLE));
        assert!(
            self.stderr.contains(hook::NOT_KEPT_WHOLE),
            "{}",
            self.stderr
        );
        for marker in refused {
            assert!(!self.stderr.contains(marker), "{marker}: {}", self.stderr);
        }
    }

    /// No receipt for a post whose answer never came, and that post is not told again.
    fn unconfirmed(&self) {
        assert!(self.stdout.is_empty(), "{}", self.stdout);
        assert!(self.stderr.contains("not confirmed"), "{}", self.stderr);
        assert!(
            !self.stderr.contains(hook::NOT_KEPT_WHOLE),
            "{}",
            self.stderr
        );
    }
}

/// A clean reply (`race`: the same session's other end completed the opening first, so the door
/// refuses the continuation and the reply is kept as a turn of its own). `lose`: the answer to the
/// last post is lost after the door committed it.
fn reply(v: &mut Vault, race: bool, lose: bool) {
    let (room, open) = v.opening();
    let input = r#"{"asked":"plant beans","said":"beans planted"}"#;
    let after_commit = if lose {
        AfterCommit::Drop
    } else {
        AfterCommit::Forward
    };
    let relay = Relay {
        close_before: race.then_some(1),
        after_commit,
        ..Relay::default()
    };
    let end = v.end(&room, "garden", input, relay);
    let turns = v.turns(&room);
    let kept = &turns[0];
    assert_eq!(turns.len(), if race { 2 } else { 1 });
    // One post each, never one more on a lost answer.
    assert_eq!(end.posts.len(), turns.len());
    assert_eq!(end.posts[0].0, open["turn"]);
    if race {
        // Only losing the open turn is a reason to tell the reply as a turn of its own.
        assert_eq!(end.posts[0].1, LINK_REFUSED);
        assert_eq!(end.posts[1], (Value::Null, Value::Null));
        assert_ne!(kept["turn"], open["turn"]);
    } else {
        assert_eq!(end.posts[0].1, Value::Null);
        assert_eq!(kept["turn"], open["turn"]);
    }
    assert_eq!(kept["end"], "Complete");
    let text = kept["messages"].to_string();
    assert!(text.contains("lead text 13:beans planted"), "{text}");
    assert!(!json!(turns).to_string().contains(hook::UNREAD));
    if lose {
        end.unconfirmed();
    } else {
        let turn = kept["turn"].as_str().unwrap();
        assert_eq!(end.stdout, format!("kept turn {turn} in room {room}\n"));
    }
    assert!(!v.start(&room, "garden").contains(LOSS));
    assert_eq!(v.turns(&room).len(), turns.len() + 1);
}

/// The door committed the post, and its answer came back as something else: no receipt, and the
/// post is not told again. `garden` goes on with its opening; `another` posts a turn of its own.
fn unconfirmed_answer(v: &mut Vault, session: &str, answer: Value) {
    let (room, open) = v.opening();
    let relay = Relay {
        after_commit: AfterCommit::Replace(answer),
        ..Relay::default()
    };
    let end = v.end(&room, session, "only once", relay);
    end.unconfirmed();
    assert!(!end.stderr.contains("only once"), "{}", end.stderr);
    let own = session != "garden";
    let continued = if own {
        Value::Null
    } else {
        open["turn"].clone()
    };
    assert_eq!(end.posts, [(continued, Value::Null)]);
    let turns = v.turns(&room);
    assert_eq!(turns.len(), if own { 2 } else { 1 });
    assert_eq!(turns[0]["end"], "Complete");
    if own {
        // The other session's opening is left as it was.
        assert_eq!(turns[1], open);
    }
    assert_eq!(
        turns[0]["messages"]
            .to_string()
            .matches("only once")
            .count(),
        1
    );
}

/// The door's secret scan refuses the reply (on the seat's stamp the end adds to it). A refusal of
/// the continuation is of the work itself: it is never told again as a turn of its own, and the
/// opening gets the ONE line. `close_before`: the same session's other end completes the opening
/// first: before the continuation (1), so the door refuses it as a link, the reply is told as a
/// turn of its own, which the scan refuses too, and the line to the completed opening is refused;
/// or before the line (2), so only the line is refused. An end of another session, or of another
/// ask, matches no opening: its own post is refused, and the opening gets no line.
fn refused(v: &mut Vault, session: &str, asked: &str, close_before: Option<usize>) {
    let (room, open) = v.opening();
    let fixture = scan_fixture();
    let input = json!({"asked":asked,"said":"reply-marker"});
    let relay = Relay {
        close_before,
        model: &fixture,
        ..Relay::default()
    };
    let end = v.end(&room, session, &input.to_string(), relay);
    end.refused(&[asked, "reply-marker", &fixture]);
    assert!(end.stderr.contains(SECRET_REFUSED), "{}", end.stderr);
    let turns = v.turns(&room);
    if (session, asked) != ("garden", "plant beans") {
        assert_eq!(end.posts, [(Value::Null, json!(SECRET_REFUSED))]);
        assert_eq!(turns, [open]);
        assert!(!v.start(&room, session).contains(LOSS));
        return;
    }
    let opening = open["turn"].clone();
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0]["turn"], opening);
    if close_before.is_none() {
        let posts = [
            (opening.clone(), json!(SECRET_REFUSED)),
            (opening, Value::Null),
        ];
        assert_eq!(end.posts, posts, "{}", end.stderr);
        check_notice(v, &room, &open, &turns[0]);
        return;
    }
    let posts = if close_before == Some(1) {
        vec![
            (opening.clone(), json!(LINK_REFUSED)),
            (Value::Null, json!(SECRET_REFUSED)),
            (opening, json!(LINK_REFUSED)),
        ]
    } else {
        vec![
            (opening.clone(), json!(SECRET_REFUSED)),
            (opening, json!(LINK_REFUSED)),
        ]
    };
    assert_eq!(end.posts, posts, "{}", end.stderr);
    assert!(end.stderr.contains("refused too"), "{}", end.stderr);
    assert_eq!(turns[0]["end"], "Complete");
    assert!(!turns[0]["messages"].to_string().contains(hook::UNREAD));
}

/// Both posts refused, and the opening still Incomplete: the continuation loses a race (answered by
/// the relay), the reply is told again as a turn of its own, and the door's scan refuses that. The
/// opening gets the ONE line, and the next start names the lost turn.
fn raced_then_refused(v: &mut Vault) {
    let (room, open) = v.opening();
    let fixture = scan_fixture();
    let input = json!({"asked":"plant beans","said":"reply-marker"});
    let relay = Relay {
        refuse_first: Some(STALE),
        model: &fixture,
        ..Relay::default()
    };
    let end = v.end(&room, "garden", &input.to_string(), relay);
    end.refused(&["plant beans", "reply-marker", &fixture]);
    assert!(end.stderr.contains(SECRET_REFUSED), "{}", end.stderr);
    let posts = [
        (open["turn"].clone(), json!(STALE)),
        (Value::Null, json!(SECRET_REFUSED)),
        (open["turn"].clone(), Value::Null),
    ];
    assert_eq!(end.posts, posts);
    let turns = v.turns(&room);
    assert_eq!(turns.len(), 1);
    check_notice(v, &room, &open, &turns[0]);
}

/// A Gate refusal other than a race ends the work. Only the fixed notice can follow it.
fn work_refused(v: &mut Vault, word: &str) {
    let (room, open) = v.opening();
    let relay = Relay {
        refuse_first: Some(word),
        ..Relay::default()
    };
    let end = v.end(&room, "garden", "reply-marker", relay);
    end.refused(&["reply-marker"]);
    let turn = &open["turn"];
    assert_eq!(
        end.posts,
        [(turn.clone(), json!(word)), (turn.clone(), Value::Null)]
    );
    let turns = v.turns(&room);
    assert_eq!(turns.len(), 1);
    check_notice(v, &room, &open, &turns[0]);
}

/// With no opening the scan can still refuse the independent post. A refused room read must
/// not add a second status line or cause a retry.
fn refused_without_opening(v: &mut Vault, refuse_read: bool) {
    let room = v.room();
    let fixture = scan_fixture();
    let relay = Relay {
        refuse_read,
        model: &fixture,
        ..Relay::default()
    };
    let end = v.end(&room, "garden", "reply-marker", relay);
    end.refused(&["reply-marker", &fixture]);
    assert_eq!(end.posts, [(Value::Null, json!(SECRET_REFUSED))]);
    assert!(v.turns(&room).is_empty());
}

/// The opening holds ONE more message, the fixed line, and the next start names the lost turn.
fn check_notice(v: &Vault, room: &str, open: &Value, turn: &Value) {
    let line = format!("{}{}", hook::UNREAD, hook::NOT_KEPT_WHOLE);
    assert_eq!(turn["turn"], open["turn"]);
    assert_eq!(turn["end"], "Incomplete");
    let before = open["messages"].as_array().unwrap();
    let messages = turn["messages"].as_array().unwrap();
    assert_eq!(messages.len(), before.len() + 1);
    assert_eq!(&messages[..before.len()], before);
    assert_eq!(messages[before.len()]["text"], line);
    // The header's first line holds it whole, for a start that reads no more of the turn.
    let args = json!({"room":room,"after":null,"rows":8,"order":"NewestFirst","limit":0});
    let place = v.place.as_str();
    let page = v.done(&[
        "call",
        "talk.read.room",
        "--place",
        place,
        &args.to_string(),
    ]);
    let headers = page["turn_headers"].as_array().unwrap();
    let header = headers.iter().find(|h| h["turn"] == open["turn"]).unwrap();
    assert_eq!(header["messages"][before.len()]["text"], line);
    let next = v.start(room, "garden");
    assert_eq!(next.matches(LOSS).count(), 1, "{next}");
    let loss = next.lines().find(|l| l.contains(LOSS)).unwrap();
    let id = open["turn"].as_str().unwrap();
    assert!(
        loss.contains(&format!("turn {id} in room {room}")),
        "{loss}"
    );
    assert!(loss.contains(hook::NOT_KEPT_WHOLE), "{loss}");
}

/// A newer opening of another session, the room's head, never gets the line.
fn foreign_newer_opening(v: &mut Vault) {
    let (room, open) = v.opening();
    let out = v.hook(&v.door, &room, "another", "start", "plant beans");
    assert!(out.status.success());
    let before = v.turns(&room);
    assert_eq!(before.len(), 2);
    let fixture = scan_fixture();
    let relay = Relay {
        model: &fixture,
        ..Relay::default()
    };
    let end = v.end(&room, "garden", "reply-marker", relay);
    end.refused(&["reply-marker", &fixture]);
    let posts = [
        (open["turn"].clone(), json!(SECRET_REFUSED)),
        (open["turn"].clone(), Value::Null),
    ];
    assert_eq!(end.posts, posts);
    let after = v.turns(&room);
    assert_eq!(after.len(), 2);
    assert_eq!(before[0], after[0]);
    check_notice(v, &room, &open, &after[1]);
}

/// The local scan refuses the reply before any post: only the line is told. Again: the opening
/// already says its end is lost, so nothing more is told.
fn scan_refused(v: &mut Vault) {
    let (room, open) = v.opening();
    let fixture = scan_fixture();
    let input = json!({"asked":"plant beans","said":format!("reply-marker {fixture}")});
    let first = v.end(&room, "garden", &input.to_string(), Relay::default());
    assert_eq!(first.posts, [(open["turn"].clone(), Value::Null)]);
    let turns = v.turns(&room);
    assert_eq!(turns.len(), 1);
    let again = v.end(&room, "garden", &input.to_string(), Relay::default());
    assert!(again.posts.is_empty());
    assert_eq!(v.turns(&room), turns);
    for end in [first, again] {
        end.refused(&["plant beans", "reply-marker", &fixture]);
        assert!(end.stderr.contains("private material"), "{}", end.stderr);
    }
    check_notice(v, &room, &open, &turns[0]);
}

/// Each refused end marks the newest opening of the session it matches, ONE line each: never a
/// second line on an opening that already says its end is lost.
fn repeated_end(v: &mut Vault) {
    let (room, older) = v.opening();
    v.start(&room, "garden");
    let before = v.turns(&room);
    assert_eq!(before.len(), 2);
    assert_eq!(before[1], older);
    let newer = &before[0];
    let fixture = scan_fixture();
    for marked in [Some(newer), Some(&older), None] {
        let end = v.end(&room, "garden", &fixture, Relay::default());
        end.refused(&[&fixture]);
        let posts: Vec<_> = marked
            .map(|t| (t["turn"].clone(), Value::Null))
            .into_iter()
            .collect();
        assert_eq!(end.posts, posts);
    }
    let after = v.turns(&room);
    assert_eq!(after.len(), 2);
    for (turn, open) in after.iter().zip([newer, &older]) {
        assert_eq!(turn["turn"], open["turn"]);
        assert_eq!(
            turn["messages"].to_string().matches(hook::UNREAD).count(),
            1
        );
    }
}

/// The line's own answer is lost: it is not told again, and the end still says its word.
fn lost_notice_answer(v: &mut Vault) {
    let (room, open) = v.opening();
    let fixture = scan_fixture();
    let relay = Relay {
        after_commit: AfterCommit::Drop,
        ..Relay::default()
    };
    let end = v.end(&room, "garden", &fixture, relay);
    end.refused(&[&fixture]);
    assert!(end.stderr.contains("not confirmed"), "{}", end.stderr);
    assert_eq!(end.posts, [(open["turn"].clone(), Value::Null)]);
    let turns = v.turns(&room);
    assert_eq!(turns.len(), 1);
    check_notice(v, &room, &open, &turns[0]);
}

/// Nothing handed is no refusal: no post, no word, the opening as it was.
fn empty_end(v: &mut Vault) {
    let (room, open) = v.opening();
    for empty in ["", "  ", "{}", r#"{"session_id":"garden"}"#] {
        let end = v.end(&room, "garden", empty, Relay::default());
        assert!(end.posts.is_empty());
        assert!(end.stdout.is_empty(), "{}", end.stdout);
        assert!(end.stderr.contains("the turn is empty"), "{}", end.stderr);
    }
    assert_eq!(v.turns(&room), [open]);
    assert!(!v.start(&room, "garden").contains(LOSS));
}

#[test]
fn end_notice() {
    let mut v = Vault::new();
    for race in [false, true] {
        reply(&mut v, race, false);
        reply(&mut v, race, true);
    }
    // Neither kind of post can be retried on an absent or contradictory answer, even when
    // one part of the answer looks like a lost race.
    let unknown = [
        json!({}),
        json!({"result":{"answer":"held"}}),
        json!({"result":{"answer":"done","output":{}}}),
        json!({"error":{"code":1,"message":"refused (gate.stale): no reply"}}),
        json!({"error":{"code":1,"data":{"word":door::PATH_SILENT}}}),
        json!({"result":null,"error":{"code":1,"data":{"word":"gate.stale"}}}),
        json!({"result":{"answer":"done","output":{"turn":"x"}},"error":{"data":{"word":STALE}}}),
    ];
    for answer in &unknown {
        unconfirmed_answer(&mut v, "garden", answer.clone());
        unconfirmed_answer(&mut v, "another", answer.clone());
    }
    refused(&mut v, "garden", "plant beans", None);
    refused(&mut v, "garden", "plant beans", Some(1));
    refused(&mut v, "garden", "plant beans", Some(2));
    refused(&mut v, "another", "plant beans", None);
    refused(&mut v, "garden", "water beans", None);
    raced_then_refused(&mut v);
    work_refused(&mut v, "gate.not_available_here");
    work_refused(&mut v, "reply-marker");
    refused_without_opening(&mut v, false);
    refused_without_opening(&mut v, true);
    foreign_newer_opening(&mut v);
    scan_refused(&mut v);
    repeated_end(&mut v);
    lost_notice_answer(&mut v);
    empty_end(&mut v);
}
