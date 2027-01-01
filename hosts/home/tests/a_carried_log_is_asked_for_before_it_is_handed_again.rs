//! Real import.session recovery. The proxy orders asks, commits and lost replies
//! with explicit signals. Timeouts detect hangs and never choose the winner.
use crate::far::{Door, Far, Hook, Imports, ONEIRON, Ran, SentImport, done};
use crate::project::members;
use core_gate::kinds::{
    TABLE_HELD, TABLE_SESSION_BINDING, TABLE_SESSION_KEPT, TABLE_SESSION_SPAN,
    TABLE_SESSION_UPLOAD, TABLE_WAITING,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::rows::conversation::{SessionBody, TABLE_SESSION};
use core_pack_api::rows::scope::Place;
use host_node::door::DOOR_VAR;
use host_node::hook::{HARNESS_GONE_GRACE_SECONDS, OPEN_TURNS, SESSION_LOGS};
use proofs_host::kit::{list, sha256, words};
use proofs_host::program::{Home, program_is, read, text, world};
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Read};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PIECE: usize = 32 * 1024;
const FAILSAFE: Duration = Duration::from_secs(120);
const WAITED_DAYS_SECS: u64 = 7 * 86_400;
const MISSING: &str = "not all in the vault yet";
const EXPIRED: &str = "did not come in 7 days: its mark is let go";

struct Pause<T> {
    arrived: mpsc::Sender<T>,
    release: mpsc::Receiver<()>,
}

struct Waiting<T> {
    arrived: mpsc::Receiver<T>,
    release: mpsc::Sender<()>,
}

fn pause<T>() -> (Pause<T>, Waiting<T>) {
    let (send, arrived) = mpsc::channel();
    let (release, receive) = mpsc::channel();
    (
        Pause {
            arrived: send,
            release: receive,
        },
        Waiting { arrived, release },
    )
}

impl<T> Pause<T> {
    fn hold(self, event: T) -> Option<()> {
        self.arrived.send(event).ok()?;
        self.release.recv_timeout(FAILSAFE).ok()
    }
}

impl<T> Waiting<T> {
    fn wait(&self) -> T {
        self.arrived.recv_timeout(FAILSAFE).expect("proxy event")
    }

    fn resume(self) {
        self.release.send(()).expect("release proxy");
    }
}

#[derive(Clone)]
enum Override {
    OlderRefusal,
    Drop,
    Output(Value),
}

impl Override {
    fn reply(self, id: Value) -> Option<String> {
        match self {
            Self::Drop => None,
            Self::Output(value) => Some(done(id, value, json!({}))),
            Self::OlderRefusal => {
                let why = "piecewise import.session requires offset";
                let error = json!({"code":-32000,"message":why,"data":{"word":"import.input_unreadable","why":why}});
                Some(format!(
                    "{}\n",
                    json!({"jsonrpc":"2.0","id":id,"error":error})
                ))
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Commit {
    BeforeDisconnect,
    AfterDisconnect,
}

enum Last {
    Commit {
        answer: mpsc::Sender<Value>,
        delay: Option<Pause<()>>,
    },
    Crash(Pause<()>),
}

struct Plan {
    // For a second link, skip the initial probe of the already kept bytes.
    turn: Option<String>,
    saw_zero: bool,
    last: Last,
}

impl Plan {
    fn matches(&mut self, piece: &SentImport) -> bool {
        if let Some(turn) = &self.turn {
            if piece.turn.as_ref() != Some(turn) {
                return false;
            }
            self.saw_zero |= piece.offset == Some(0);
            if !self.saw_zero {
                return false;
            }
        }
        piece
            .offset
            .zip(piece.total)
            .is_some_and(|(at, total)| at + piece.bytes.len() >= total)
    }
}

#[derive(Default, Debug)]
struct Traffic {
    asks: Vec<(SentImport, Option<Value>)>,
    sent: Vec<SentImport>,
}

#[derive(Default)]
struct Proxy {
    traffic: Traffic,
    plan: Option<Plan>,
    pause: Option<(String, Pause<Value>)>,
    reply: Option<Override>,
}

type FarSeat = Far<Mutex<Proxy>>;

impl Imports for Mutex<Proxy> {
    fn import(
        &self,
        hook: &mut UnixStream,
        id: Value,
        args: SentImport,
        forward: impl FnOnce() -> Option<String>,
    ) -> Option<String> {
        if args.snapshot.is_some()
            && args.offset.is_none()
            && args.total.is_some()
            && args.bytes.is_empty()
        {
            let (reply, pause) = {
                let mut proxy = self.lock().unwrap();
                let pause = proxy.pause.take_if(|(native, _)| *native == args.native);
                (proxy.reply.clone(), pause)
            };
            if let Some(reply) = reply {
                self.lock().unwrap().traffic.asks.push((args, None));
                return reply.reply(id);
            }
            let answer = forward()?;
            let body: Value = serde_json::from_str(&answer).expect("vault answer");
            self.lock()
                .unwrap()
                .traffic
                .asks
                .push((args, Some(body.clone())));
            if let Some((_, pause)) = pause {
                pause.hold(body)?;
            }
            return Some(answer);
        }

        let plan = {
            let mut proxy = self.lock().unwrap();
            let plan = proxy.plan.take_if(|p| p.matches(&args));
            proxy.traffic.sent.push(args);
            plan
        };
        match plan.map(|p| p.last) {
            None => return forward(),
            Some(Last::Crash(pause)) => {
                pause.hold(())?;
                hook.shutdown(Shutdown::Both).unwrap();
            }
            Some(Last::Commit { answer, delay }) => {
                let still_waiting = delay.is_none();
                if let Some(pause) = delay {
                    hook.shutdown(Shutdown::Both).unwrap();
                    pause.hold(())?;
                }
                let reply = forward()?;
                if still_waiting {
                    hook.set_nonblocking(true).unwrap();
                    assert!(
                        matches!(hook.read(&mut [0]),Err(e) if e.kind()==io::ErrorKind::WouldBlock),
                        "vault must commit while the hook is still waiting"
                    );
                    hook.shutdown(Shutdown::Both).unwrap();
                }
                answer
                    .send(serde_json::from_str(&reply).expect("vault answer"))
                    .ok()?;
            }
        }
        None
    }
}

struct Pending {
    wait: Option<Waiting<()>>,
    reply: mpsc::Receiver<Value>,
}

impl Pending {
    fn release(self) -> Value {
        if let Some(wait) = self.wait {
            wait.resume();
        }
        self.reply
            .recv_timeout(FAILSAFE)
            .expect("vault replied to last piece")
    }
}

impl Door<Mutex<Proxy>> {
    fn traffic(&self) -> Traffic {
        std::mem::take(&mut self.state.lock().unwrap().traffic)
    }

    fn plan(&self, turn: Option<&str>, last: Last) {
        self.state.lock().unwrap().plan = Some(Plan {
            turn: turn.map(str::to_owned),
            saw_zero: false,
            last,
        });
    }

    fn override_asks(&self, mode: Option<Override>) {
        self.state.lock().unwrap().reply = mode;
    }

    fn hold_ask(&self, s: &str) -> Waiting<Value> {
        let (pause, wait) = pause();
        self.state.lock().unwrap().pause = Some((s.into(), pause));
        wait
    }

    fn drop_reply(&self, order: Commit, turn: Option<&str>, run: impl FnOnce() -> Ran) -> Pending {
        let (answer, reply) = mpsc::channel();
        let (delay, wait) = match order {
            Commit::BeforeDisconnect => (None, None),
            Commit::AfterDisconnect => {
                let (pause, wait) = pause();
                (Some(pause), Some(wait))
            }
        };
        self.plan(turn, Last::Commit { answer, delay });
        let ran = run();
        assert!(ran.err.contains(MISSING), "{order:?}: {ran:?}");
        if let Some(wait) = &wait {
            wait.wait();
        }
        Pending { wait, reply }
    }
}

impl FarSeat {
    fn new(home: &Home, name: &str) -> Self {
        Self::for_room(home, name, None, PIECE)
    }

    fn for_room(home: &Home, name: &str, room: Option<Value>, piece: usize) -> Self {
        let [seat] = members(home, [name]);
        let room = match room {
            None => home.room(&[&seat]),
            Some(room) => {
                home.enters(&room, &seat);
                room
            }
        };
        let mut far = Self::attach(home, seat, room, Mutex::default());
        // Keep real piecewise imports within the test's deadlines on debug builds.
        assert!(far.carries.contains("PIECE = 512 * 1024"));
        assert!(far.carries.contains("RECOVERY = 10"));
        far.carries = far
            .carries
            .replace("PIECE = 512 * 1024", &format!("PIECE = {piece}"))
            .replace("RECOVERY = 10", "RECOVERY = 180");
        far
    }

    fn stop(&self, s: &str) -> Ran {
        let event = json!({"hook_event_name":"Stop","session_id":s,"transcript_path":self.log(s)});
        self.invoke(&self.carries, Hook::End, &event).success()
    }

    fn start_without_kit(&self, s: &str, prompt: &str) -> Ran {
        let event = json!({"hook_event_name":"UserPromptSubmit","session_id":s,"prompt":prompt});
        let mut cmd = Command::new(ONEIRON);
        #[cfg(target_os = "macos")]
        crate::mac_session::identify(&mut cmd, self.home_dir.path());
        cmd.arg("--as")
            .arg(&self.seat.folder)
            .args([
                "hook",
                "start",
                "--place",
                &self.place.to_string(),
                "--room",
                text(&self.room),
            ])
            .env(DOOR_VAR, &self.door.at)
            .env("HOME", self.home_dir.path())
            .env_remove("SSH_CONNECTION")
            .env_remove("ONEIRON_HARNESS");
        Ran::run(&mut cmd, event.to_string().as_bytes()).success()
    }

    fn path(&self, s: &str, folder: &str) -> PathBuf {
        self.seat
            .folder
            .join(folder)
            .join(hex::encode(s.as_bytes()))
    }

    fn vault_mark(&self, s: &str) -> Option<Value> {
        let path = self.path(s, SESSION_LOGS);
        path.try_exists()
            .unwrap()
            .then(|| serde_json::from_slice(&fs::read(path).unwrap()).unwrap())
    }

    fn write_mark(&self, s: &str, mark: Value) {
        let path = self.path(s, SESSION_LOGS);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, mark.to_string()).unwrap();
    }

    fn edit(&self, s: &str, edit: impl FnOnce(&mut Value)) {
        let mut mark = self.vault_mark(s).expect("vault mark");
        edit(&mut mark);
        self.write_mark(s, mark);
    }

    fn remove_kit_mark(&self, s: &str) {
        let (path, _) = self.kit_mark_file(s).expect("kit mark");
        fs::remove_file(path).unwrap();
    }

    fn cleared(&self, s: &str) {
        if let Some(mark) = self.vault_mark(s) {
            assert_eq!(mark["owed"], false, "{mark}");
            assert_eq!(mark["links"], json!([]), "{mark}");
            assert!(
                mark["unsure_version"].is_null() && mark["missed"].is_null(),
                "{mark}"
            );
            assert_eq!(mark["misses"], 0, "{mark}");
        }
    }

    fn turn(&self, home: &Home, prompt: &str) -> (String, Option<String>) {
        let page = home.turns(&self.room, 200);
        let turn = list(&page["turns"])
            .iter()
            .find(|t| words(t).contains(prompt))
            .unwrap_or_else(|| panic!("turn {prompt} missing: {page}"));
        (
            text(&turn["turn"]).to_owned(),
            turn["row"]["started_session"].as_str().map(str::to_owned),
        )
    }

    fn links(&self, home: &Home, sid: &str, turns: &[&str]) -> Value {
        let session = home.owner(
            "talk.read.session",
            json!({"session":sid,"after":null,"binding":null,"offset":null}),
        );
        let links = list(&session["links"]);
        for turn in turns {
            assert!(
                links.contains(&json!({"room":self.room,"turn":turn})),
                "{links:?}"
            );
        }
        session
    }
}

fn home_with(packs: &[&str]) -> Home {
    program_is(ONEIRON);
    let home = Home::with(packs);
    home.set("board.start.deadline_ms", json!({"Int":180_000}));
    home
}

fn home_with_import() -> Home {
    home_with(&["notes", "talk", "import"])
}

fn one_import(home: &mut Home) {
    home.stop();
    let count = home
        .machine
        .stored_rows()
        .into_iter()
        .filter(|(k, row)| {
            k.table == TABLE_SESSION
                && row
                    .read_in_form::<SessionBody>()
                    .is_ok_and(|b| !b.kept.is_empty())
        })
        .count();
    assert_eq!(count, 1, "one session after recovery");
}

fn claude_exchange(s: &str, idx: usize, ask: &str, answer: &str) -> String {
    let user = json!({"type":"user","uuid":format!("u-{idx}"),"sessionId":s,"timestamp":"2026-12-25T00:00:00Z",
        "message":{"role":"user","content":ask}});
    let reply = json!({"type":"assistant","uuid":format!("a-{idx}"),"sessionId":s,"timestamp":"2026-12-25T00:00:01Z",
        "message":{"role":"assistant","content":[{"type":"text","text":answer}]}});
    format!("{user}\n{reply}\n")
}

struct Log<'a> {
    native: &'a str,
    prompt: &'a str,
    whole: String,
    snapshot: String,
}

impl<'a> Log<'a> {
    fn new(native: &'a str, prompt: &'a str, whole: String) -> Self {
        Self {
            native,
            prompt,
            snapshot: sha256(whole.as_bytes()),
            whole,
        }
    }

    fn heavy(native: &'a str, prompt: &'a str, n: usize) -> Self {
        let pad = "measured grain sack ".repeat(35);
        let mut whole = String::new();
        for i in 0..n {
            let ask = if i + 1 == n {
                prompt.to_owned()
            } else {
                format!("step {i}: weigh sack {i} {pad}")
            };
            let answer = format!("recorded sack {i}: {pad}");
            whole.push_str(&claude_exchange(native, i, &ask, &answer));
        }
        assert!(whole.len() > 3 * PIECE);
        Self::new(native, prompt, whole)
    }

    fn last_offset(&self) -> usize {
        ((self.whole.len() - 1) / PIECE) * PIECE
    }

    fn ask(&self) -> Value {
        json!({"harness":"claude-code", "native":self.native, "bytes":[],
            "snapshot":self.snapshot,"total":self.whole.len()})
    }

    fn for_turn(&self, room: &Value, turn: &str) -> Value {
        let mut ask = self.ask();
        ask["room"] = room.clone();
        ask["turn"] = json!(turn);
        ask
    }

    fn piece(&self, room: &Value, turn: &str, range: std::ops::Range<usize>) -> Value {
        let mut args = self.for_turn(room, turn);
        args["offset"] = json!(range.start);
        args["bytes"] = json!(&self.whole.as_bytes()[range]);
        args
    }

    fn matches(&self, args: &SentImport) -> bool {
        args.native == self.native
            && args.harness == "claude-code"
            && args.snapshot.as_ref() == Some(&self.snapshot)
            && args.total == Some(self.whole.len())
    }

    fn asked_without_resending(&self, far: &FarSeat) {
        let traffic = far.door.traffic();
        assert!(
            traffic.asks.iter().any(|(args, _)| self.matches(args)),
            "{traffic:?}"
        );
        assert!(traffic.sent.is_empty(), "{traffic:?}");
        far.cleared(self.native);
    }

    fn check_reply(&self, traffic: &Traffic, expected: Value) {
        assert!(
            traffic.asks.iter().any(|(args, reply)| self.matches(args)
                && reply.as_ref().and_then(|r| r.pointer("/result/output")) == Some(&expected)),
            "{}: expected {expected}, got {:?}",
            self.native,
            traffic.asks
        );
    }

    fn begin(&self, home: &Home, far: &FarSeat) -> String {
        // Previous exchanges must be on disk before the hook measures the current ask's position.
        let (at, _) = self.whole.match_indices('\n').rev().nth(2).unwrap();
        fs::write(far.log(self.native), &self.whole[..=at]).unwrap();
        far.start(self.native, self.prompt);
        let (turn, _) = far.turn(home, self.prompt);
        fs::write(far.log(self.native), &self.whole).unwrap();
        turn
    }

    fn pending(&self, home: &Home, far: &FarSeat, order: Commit) -> (String, Pending) {
        let turn = self.begin(home, far);
        let held = far.door.drop_reply(order, None, || far.stop(self.native));
        if matches!(order, Commit::AfterDisconnect) {
            assert!(
                far.turn(home, self.prompt).1.is_none(),
                "held piece committed early"
            );
        }
        (turn, held)
    }

    fn lost_reply(&self, home: &Home, far: &FarSeat, order: Commit) -> (String, String) {
        let (turn, pending) = self.pending(home, far, order);
        let answer = pending.release();
        assert_eq!(answer["result"]["answer"], "done", "{answer}");
        let sid = far
            .turn(home, self.prompt)
            .1
            .expect("commit bound the turn");
        (turn, sid)
    }

    fn crash(&self, home: &mut Home, far: &FarSeat) -> String {
        let turn = self.begin(home, far);
        let (pause, wait) = pause();
        far.door.plan(None, Last::Crash(pause));
        thread::scope(|scope| {
            let hook = scope.spawn(|| far.stop(self.native));
            wait.wait();
            home.lose();
            wait.resume();
            hook.join().unwrap();
        });
        home.open();
        let ack = home.by(&far.seat, "import.session", self.for_turn(&far.room, &turn));
        assert_eq!(ack["next"], self.last_offset(), "{ack}");
        turn
    }
}

fn kept_without_resending(home: &Home, order: Commit) -> Value {
    let far = FarSeat::new(home, "miller");
    let log = Log::heavy("oats", "mill the oats", 140);
    let (turn, sid) = log.lost_reply(home, &far, order);
    assert_eq!(far.vault_mark(log.native).unwrap()["owed"], true);
    let (_, mark) = far.kit_mark_file(log.native).unwrap();
    assert!(!mark["progress"].as_object().unwrap().is_empty());
    let session = far.links(home, &sid, &[&turn]);
    assert!(!list(&session["messages"]).is_empty());

    far.door.traffic();
    far.start("next", "sweep the mill").quiet();
    log.asked_without_resending(&far);
    assert!(far.kit_mark_file(log.native).is_none());
    far.links(home, &sid, &[&turn]);
    far.start_without_kit("clean", "sweep settled mark").quiet();
    assert!(far.vault_mark(log.native).is_none());

    // An older mark has no saved version. The recovery probe must precede any rewind.
    let log = Log::heavy("flour", "stack the flour", 120);
    let (turn, sid) = log.lost_reply(home, &far, order);
    far.edit(log.native, |mark| {
        mark.as_object_mut().unwrap().remove("unsure_version");
    });
    far.door.traffic();
    far.start("after-flour", "lock the barn").quiet();
    let traffic = far.door.traffic();
    assert!(
        traffic.asks.iter().any(|(args, _)| log.matches(args)),
        "{traffic:?}"
    );
    assert!(
        !traffic.sent.iter().any(|p| p.offset == Some(0)),
        "{traffic:?}"
    );
    assert!(far.kit_mark_file(log.native).is_none());
    far.links(home, &sid, &[&turn]);
    far.room
}

fn kept_without_kit(home: &Home, room: Option<Value>, order: Commit) {
    let far = FarSeat::for_room(home, "harness", room, PIECE);
    let log = Log::heavy("harness-s", "mend the harness", 140);
    let (turn, sid) = log.lost_reply(home, &far, order);
    let before = far.vault_mark(log.native).unwrap();
    assert_eq!(before["owed"], true);
    assert!(!list(&before["links"]).is_empty());
    far.door.traffic();
    far.start_without_kit("local", "start without kit").quiet();
    log.asked_without_resending(&far);
    far.links(home, &sid, &[&turn]);
    let proxy = Arc::downgrade(&far.door.state);
    drop(far);
    assert!(proxy.upgrade().is_none(), "proxy listener still running");
}

#[test]
fn a_seat_start_with_no_kit_clears_the_mark_by_the_ask_alone() {
    kept_without_kit(&home_with_import(), None, Commit::AfterDisconnect);
}

enum Recovery {
    Immediate,
    AfterBackoff,
    LostReply(Commit),
}

fn resume_after_crash(how: Recovery) -> (Home, Value) {
    let mut home = home_with_import();
    let far = FarSeat::new(&home, "builder");
    let log = Log::heavy("oak", "haul the oak beams", 200);
    let turn = log.crash(&mut home, &far);
    far.door.traffic();
    if matches!(how, Recovery::AfterBackoff) {
        for i in 1..=4 {
            far.start_without_kit(&format!("probe-{i}"), "ask while unkept");
            assert_eq!(far.door.traffic().asks.len(), usize::from(i < 4));
        }
    }
    let retry = || far.start("resume", "stack the oak beams");
    if let Recovery::LostReply(order) = how {
        let held = far.door.drop_reply(order, None, retry);
        if matches!(order, Commit::AfterDisconnect) {
            assert!(far.turn(&home, log.prompt).1.is_none());
        }
        assert_eq!(held.release()["result"]["answer"], "done");
    } else {
        retry().quiet();
    }
    let traffic = far.door.traffic();
    assert!(!traffic.asks.is_empty());
    assert_eq!(traffic.sent.len(), 1);
    assert_eq!(traffic.sent[0].offset, Some(log.last_offset()));
    if matches!(how, Recovery::LostReply(_)) {
        far.start("after-resume", "seal the oak roof").quiet();
        log.asked_without_resending(&far);
    }
    assert!(far.kit_mark_file(log.native).is_none());
    let sid = far
        .turn(&home, log.prompt)
        .1
        .expect("turn linked after recovery");
    far.links(&home, &sid, &[&turn]);
    far.cleared(log.native);
    one_import(&mut home);
    (home, far.room)
}

#[test]
fn a_host_stopped_inside_the_last_call_goes_on_from_next_and_keeps_one_session() {
    resume_after_crash(Recovery::Immediate);
}

fn two_owed_turns(order: Commit) {
    let mut home = home_with_import();
    let far = FarSeat::new(&home, "two-turns");
    let log = Log::heavy("two-turns-s", "second owed turn of log", 140);
    let first = "first owed turn of log";
    far.start(log.native, first);
    far.remove_kit_mark(log.native);
    let second = log.begin(&home, &far);
    let (one, _) = far.turn(&home, first);
    far.door.traffic();
    let held = far
        .door
        .drop_reply(order, Some(&second), || far.stop(log.native));
    if matches!(order, Commit::AfterDisconnect) {
        let ack = home.by(
            &far.seat,
            "import.session",
            log.for_turn(&far.room, &second),
        );
        assert_eq!(ack["next"], log.last_offset(), "{ack}");
    }
    assert_eq!(held.release()["result"]["answer"], "done");
    let traffic = far.door.traffic();
    assert!(
        traffic
            .sent
            .iter()
            .any(|p| p.offset == Some(0) && p.turn.as_ref() == Some(&second))
    );
    let sid = far.turn(&home, first).1.expect("first turn linked");
    far.start("third", "third check").quiet();
    let traffic = far.door.traffic();
    assert!(
        traffic
            .asks
            .iter()
            .any(|(a, _)| log.matches(a) && a.turn.as_ref() == Some(&second))
    );
    assert!(traffic.sent.is_empty());
    assert!(far.kit_mark_file(log.native).is_none());
    far.cleared(log.native);
    far.links(&home, &sid, &[&one, &second]);
    one_import(&mut home);
}

fn lost_last_piece(order: Commit) {
    let home = home_with_import();
    let room = kept_without_resending(&home, order);
    kept_without_kit(&home, Some(room), order);
    drop(home);
    resume_after_crash(Recovery::LostReply(order));
    two_owed_turns(order);
}

#[test]
fn the_kept_proofs_hold_when_the_vault_commits_before_the_hook_gives_up() {
    lost_last_piece(Commit::BeforeDisconnect);
}

#[test]
fn the_kept_proofs_hold_when_the_vault_commits_after_the_hook_gives_up() {
    lost_last_piece(Commit::AfterDisconnect);
}

#[test]
fn an_ask_that_reaches_the_vault_before_the_last_piece_keeps_one_session_and_binds_the_turn() {
    for s in ["original-first", "retry-first", "no-kit"] {
        let mut home = home_with_import();
        let far = FarSeat::new(&home, "racer");
        let log = Log::heavy(s, "ask beats last piece", 140);
        let next = json!({"next":log.last_offset()});
        let (turn, held) = log.pending(&home, &far, Commit::AfterDisconnect);
        far.door.traffic();
        if s == "no-kit" {
            far.start_without_kit("early", "before last piece");
            log.check_reply(&far.door.traffic(), next);
            let mark = far.vault_mark(s).expect("unkept mark");
            assert_eq!(mark["owed"], true);
            assert_eq!(mark["misses"], 1);
            assert!(mark["unsure_version"].is_object());
            assert!(!list(&mark["links"]).is_empty());
            assert_eq!(held.release()["result"]["answer"], "done");
            far.door.traffic();
            far.start_without_kit("kept", "after commit").quiet();
            assert!(far.door.traffic().sent.is_empty());
        } else {
            let gate = far.door.hold_ask(s);
            let reply = thread::scope(|scope| {
                let retry = scope.spawn(|| far.start("retry", "next after race"));
                assert_eq!(gate.wait()["result"]["output"], next);
                if s == "original-first" {
                    let reply = held.release();
                    assert_eq!(reply["result"]["answer"], "done");
                    gate.resume();
                    retry.join().unwrap().quiet();
                    reply
                } else {
                    gate.resume();
                    retry.join().unwrap().quiet();
                    held.release()
                }
            });
            let traffic = far.door.traffic();
            if s == "original-first" {
                let sid = text(&reply["result"]["output"]["session"]);
                log.check_reply(&traffic, next);
                log.check_reply(&traffic, json!({"session":sid,"added":0}));
                assert!(!traffic.sent.is_empty());
                assert_eq!(far.turn(&home, log.prompt).1.as_deref(), Some(sid));
            } else {
                assert!(reply.is_object(), "{reply}");
                assert!(
                    traffic
                        .sent
                        .iter()
                        .any(|p| p.offset == Some(log.last_offset()))
                );
            }
            assert!(far.kit_mark_file(s).is_none());
            far.cleared(s);
            far.start_without_kit("clean", "sweep settled mark").quiet();
        }
        assert!(far.vault_mark(s).is_none());
        let sid = far.turn(&home, log.prompt).1.expect("turn bound");
        far.links(&home, &sid, &[&turn]);
        one_import(&mut home);
    }
}

fn post(home: &Home, room: &Value, prompt: &str) -> String {
    let args = home.post(room, prompt, json!([]));
    text(&home.owner("talk.turn.post", args)["turn"]).to_owned()
}

fn erase_session(home: &mut Home, sid: &str) {
    let sid: Id = read(&json!(sid));
    home.stop();
    let rows = home.machine.stored_rows();
    assert!(rows.iter().any(|(k, _)| k.table == TABLE_SESSION_KEPT));
    let (key, _) = rows
        .into_iter()
        .find(|(k, _)| k.table == TABLE_SESSION && k.key.ends_with(&sid.to_stored()))
        .expect("session row");
    home.open();
    home.owner("memory.erase", json!(key));
}

#[test]
fn an_ask_by_another_holder_or_place_gets_a_strangers_answer() {
    let mut home = home_with_import();
    let [alice, bob] = members(&home, ["alice", "bob"]);
    let elsewhere = world();
    home.member_at(&alice, &elsewhere);
    let room = home.room(&[&alice, &bob]);
    let turn = post(&home, &room, "turn for alice");
    let unbound = post(&home, &room, "unbound turn");
    let s = "sess-f";
    let log = Log::new(
        s,
        "private work",
        claude_exchange(s, 0, "private work", "private reply"),
    );
    let split = log.whole.len() / 2;
    let ask = || log.for_turn(&room, &turn);
    let strangers = |home: &Home| {
        assert_eq!(home.by(&bob, "import.session", ask()), json!({"next":0}));
        let reply = home.call_as(&alice, &elsewhere, "import.session", log.ask());
        assert_eq!(reply["result"]["output"], json!({"next":0}));
    };
    let ack = home.by(&alice, "import.session", log.piece(&room, &turn, 0..split));
    assert_eq!(ack["next"], split);
    assert_eq!(home.by(&alice, "import.session", ask())["next"], split);
    strangers(&home);
    let landed = home.by(
        &alice,
        "import.session",
        log.piece(&room, &turn, split..log.whole.len()),
    );
    let sid = text(&landed["session"]);
    for args in [ask(), log.ask()] {
        assert_eq!(
            home.by(&alice, "import.session", args),
            json!({"session":sid,"added":0})
        );
    }
    assert_eq!(
        home.by(&alice, "import.session", log.for_turn(&room, &unbound)),
        json!({"next":0})
    );
    assert_eq!(
        home.by(&bob, "import.session", log.ask()),
        json!({"next":0})
    );
    strangers(&home);
    erase_session(&mut home, sid);
    strangers(&home);
    for args in [ask(), log.ask()] {
        assert_eq!(home.by(&alice, "import.session", args), json!({"next":0}));
    }
    home.stop();
    assert!(
        !home
            .machine
            .stored_rows()
            .iter()
            .any(|(k, _)| k.table == TABLE_SESSION_KEPT)
    );
}

#[test]
fn an_answer_the_asker_does_not_know_is_not_kept() {
    let home = home_with_import();
    let far = FarSeat::new(&home, "unknown");
    for (s, mode) in [
        ("older-refusal", Override::OlderRefusal),
        ("next-zero", Override::Output(json!({"next":0}))),
        ("no-answer", Override::Drop),
        ("unknown-shape", Override::Output(json!({"status":"maybe"}))),
    ] {
        let prompt = format!("prompt {s}");
        let log = Log::heavy(s, &prompt, 120);
        let (turn, _) = log.lost_reply(&home, &far, Commit::AfterDisconnect);
        far.door.traffic();
        far.door.override_asks(Some(mode));
        far.start_without_kit(&format!("start-{s}"), "probe without kit");
        assert!(!far.door.traffic().asks.is_empty(), "{s}");
        let mark = far
            .vault_mark(s)
            .expect("non-kept answer must leave the mark");
        assert_eq!(mark["owed"], true, "{s}: {mark}");
        assert!(!list(&mark["links"]).is_empty(), "{mark}");
        far.start(&format!("next-{s}"), &format!("after {s}"))
            .quiet();
        assert!(!far.door.traffic().sent.is_empty(), "{s}");
        far.door.override_asks(None);
        let sid = far.turn(&home, &prompt).1.expect("session linked");
        far.links(&home, &sid, &[&turn]);
    }
}

#[test]
fn the_snapshot_stands_only_in_the_gates_custody_and_the_seats_mark() {
    let mut home = home_with_import();
    let [seat, reader] = members(&home, ["seat-l4", "reader-l4"]);
    let room = home.room(&[&seat, &reader]);
    let turn = post(&home, &room, "secret turn");
    let secret = format!("sk-ant-api03-{}", "Qx7".repeat(31));
    let s = "sess-l4";
    let log = Log::new(
        s,
        "check token",
        claude_exchange(s, 0, "check token", &format!("token is {secret} end")),
    );
    let split = log.whole.find("sk-ant-api03-").unwrap() + 10;
    let place: Place = read(&home.place);
    let ingester: Id = read(&seat.id);
    // Neither the snapshot nor the legacy unkeyed upload prefix may occur on disk.
    let prefix = Id::of(
        Purpose::new("gate.session_upload"),
        &[
            &postcard::to_allocvec(&place).unwrap(),
            &ingester.to_stored(),
            b"claude-code",
            b"\0",
            s.as_bytes(),
            b"\0",
            log.snapshot.as_bytes(),
            &(log.whole.len() as u64).to_be_bytes(),
        ],
    );
    let forbidden = [
        ("clear secret", secret.into_bytes()),
        ("snapshot hex", log.snapshot.as_bytes().to_vec()),
        (
            "snapshot upper hex",
            log.snapshot.to_ascii_uppercase().into_bytes(),
        ),
        (
            "snapshot bytes",
            hex::decode::<32>(&log.snapshot).unwrap().to_vec(),
        ),
        ("unkeyed prefix", prefix.to_stored().to_vec()),
        ("unkeyed prefix hex", prefix.to_hex().into_bytes()),
    ];
    let check = |at: &str, bytes: &[u8]| {
        for (label, needle) in &forbidden {
            assert!(
                !bytes.windows(needle.len()).any(|w| w == needle),
                "{label} leaked into {at}"
            );
        }
    };
    let rows = |home: &Home| {
        let rows = home.machine.stored_rows();
        for (key, row) in &rows {
            check(&format!("{} key", key.table), &key.key);
            check(&format!("{} body", key.table), &row.body);
        }
        rows.into_iter().map(|(k, _)| k.table).collect::<Vec<_>>()
    };
    let import = |home: &Home, args| {
        let reply = home.call_as(&seat, &home.place, "import.session", args);
        check("answer + receipt", reply.to_string().as_bytes());
        reply["result"]["output"].clone()
    };
    let ack = import(&home, log.piece(&room, &turn, 0..split));
    assert_eq!(ack["next"], split);
    home.stop();
    assert!(rows(&home).contains(&TABLE_SESSION_UPLOAD));
    home.open();
    let landed = import(&home, log.piece(&room, &turn, split..log.whole.len()));
    let sid = text(&landed["session"]);
    assert_eq!(
        import(&home, log.for_turn(&room, &turn)),
        json!({"session":sid,"added":0})
    );
    let read = home.call_as(
        &reader,
        &home.place,
        "talk.read.session",
        json!({"session":sid,"after":null,"binding":null,"offset":null}),
    );
    assert_eq!(read["result"]["answer"], "done");
    check("reader session", read.to_string().as_bytes());
    check("room turns", home.turns(&room, 50).to_string().as_bytes());
    home.stop();
    let tables = rows(&home);
    for table in [
        TABLE_SESSION_KEPT,
        TABLE_SESSION_SPAN,
        TABLE_SESSION_BINDING,
    ] {
        assert!(tables.contains(&table), "missing {table}");
    }
    for table in [TABLE_SESSION_UPLOAD, TABLE_HELD, TABLE_WAITING] {
        assert!(!tables.contains(&table), "unexpected {table}");
    }
    {
        let store = home.machine.closed_store();
        for (hash, _) in store.blobs_in_use() {
            if let Some(bytes) = store.blob(&hash).unwrap() {
                check("stored blob", &bytes);
            }
        }
    }
    home.open();

    let far = FarSeat::for_room(&home, "seat-l4-far", Some(room), 1024);
    let s = "sess-l4-far";
    let secret = format!("sk-ant-api03-{}", "Kw8".repeat(31));
    let whole = claude_exchange(s, 0, "first line", &"padding words ".repeat(120))
        + &claude_exchange(s, 1, "secret line", &format!("token {secret} done"));
    let snapshot = sha256(whole.as_bytes());
    let start = far.start(s, "secret line");
    fs::write(far.log(s), whole).unwrap();
    let stop = far.stop(s);
    for stream in [start.out, start.err, stop.out, stop.err] {
        assert!(
            !stream.contains(&secret) && !stream.contains(&snapshot),
            "sensitive hook output"
        );
    }
    if let Some(mark) = far.vault_mark(s) {
        assert!(!mark.to_string().contains(&secret));
    }
}

fn ago(seconds: u64) -> u64 {
    let since = (SystemTime::now() - Duration::from_secs(seconds))
        .duration_since(UNIX_EPOCH)
        .unwrap();
    u64::try_from(since.as_nanos()).unwrap()
}

#[test]
fn an_unkept_carried_marks_ask_backs_off_as_a_missed_hand_over_does() {
    let mut home = home_with_import();
    let mut room = None;
    for (s, prompt, n) in [
        ("next", "backoff on next", 140),
        ("unknown", "backoff on unknown", 120),
        ("drop", "backoff on no answer", 120),
    ] {
        let far = FarSeat::for_room(&home, s, room, PIECE);
        room = Some(far.room.clone());
        let log = Log::heavy(s, prompt, n);
        let (_, sid) = log.lost_reply(&home, &far, Commit::AfterDisconnect);
        if s == "next" {
            erase_session(&mut home, &sid);
        }
        far.door.traffic();
        let probe = |i, asks| {
            far.start_without_kit(&format!("bo-{s}-{i}"), "probe");
            assert_eq!(far.door.traffic().asks.len(), asks, "{s}: attempt {i}");
            far.vault_mark(s).expect("unkept mark survives")
        };
        for i in 1..=3 {
            far.door.override_asks(match (s, i) {
                ("unknown", 1) => Some(Override::OlderRefusal),
                ("unknown", 2) => Some(Override::Output(json!({"status":"maybe"}))),
                ("unknown", 3) => Some(Override::Output(json!({"session":"s","added":1}))),
                ("drop", _) => Some(Override::Drop),
                _ => None,
            });
            let mark = probe(i, 1);
            assert_eq!(mark["misses"], i, "{s}: {mark}");
            assert!(mark["tried"].as_u64().unwrap() > 0);
            assert!(mark["unsure_version"].is_object());
            assert!(!mark["missed"].to_string().contains(&log.snapshot));
        }
        assert_eq!(probe(4, 0)["misses"], 3);
        if s == "next" {
            // 90 seconds clears the first 60-second delay but not its 120-second successor.
            far.edit(s, |m| m["tried"] = json!(ago(90)));
            assert_eq!(probe(5, 1)["misses"], 4);
            far.edit(s, |m| m["tried"] = json!(ago(90)));
            assert_eq!(probe(6, 0)["misses"], 4);
        }
    }
}

#[test]
fn an_unkept_carried_mark_is_let_go_after_the_waited_days() {
    let mut home = home_with_import();
    let mut room = None;
    for (s, n, backed_off) in [("unkept", 140, false), ("backed-off", 120, true)] {
        let far = FarSeat::for_room(&home, s, room, PIECE);
        room = Some(far.room.clone());
        let prompt = format!("expire {s}");
        let log = Log::heavy(s, &prompt, n);
        let (_, sid) = log.lost_reply(&home, &far, Commit::AfterDisconnect);
        if backed_off {
            far.remove_kit_mark(s);
            far.edit(s, |m| {
                m["misses"] = json!(5);
                m["tried"] = json!(ago(0));
            });
        } else {
            erase_session(&mut home, &sid);
            far.door.traffic();
            far.start_without_kit("fresh", "still fresh");
            assert_eq!(far.door.traffic().asks.len(), 1);
            assert!(far.vault_mark(s).is_some());
        }
        far.edit(s, |m| m["at"] = json!(ago(WAITED_DAYS_SECS + 60)));
        far.door.traffic();
        let ran = if backed_off {
            far.start("kit-next", "kit start cleans expired")
        } else {
            far.start_without_kit("old", "past seven days")
        };
        assert!(far.door.traffic().asks.is_empty());
        assert!(far.vault_mark(s).is_none());
        assert!(ran.err.contains(EXPIRED), "{ran:?}");
    }
}

#[test]
fn a_recovery_ask_that_meets_no_door_or_no_import_stops_the_round_as_a_hand_over_does() {
    let home = home_with_import();
    let far = FarSeat::new(&home, "stop");
    let base = ago(120);
    for (s, at) in [("first", base), ("second", base + 10_000_000_000)] {
        let prompt = format!("stop round {s}");
        Log::heavy(s, &prompt, 120).lost_reply(&home, &far, Commit::AfterDisconnect);
        far.remove_kit_mark(s);
        far.edit(s, |m| {
            assert!(m["unsure_version"].is_object());
            m["at"] = json!(at);
            m["misses"] = json!(0);
            m["missed"] = Value::Null;
        });
    }
    fs::write(
        far.log("local"),
        claude_exchange("local", 0, "local ask", "local said"),
    )
    .unwrap();
    far.write_mark("local",json!({
        "session":"local","at":base+20_000_000_000_u64,"log":far.log("local"),
        "named":true,"place":far.place.to_string(),"runs":"machine local\nharness 999999999/1","owed":true,
    }));

    far.door.override_asks(Some(Override::Drop));
    far.door.traffic();
    far.start_without_kit("no-answer", "door unreachable");
    let traffic = far.door.traffic();
    assert_eq!(traffic.natives(), ["first"]);
    assert!(traffic.sent.is_empty());
    let first = far.vault_mark("first").unwrap();
    let second = far.vault_mark("second").unwrap();
    assert_eq!(first["misses"], 1);
    assert!(first["missed"].is_string());
    assert_eq!(second["misses"], 0);
    assert!(second["missed"].is_null());

    far.edit("first", |m| {
        m["misses"] = json!(0);
        m["missed"] = Value::Null;
    });
    far.door.override_asks(Some(Override::OlderRefusal));
    far.start_without_kit("refused", "per-item refusal continues");
    assert_eq!(far.door.traffic().natives(), ["first", "second"]);
    for s in ["first", "second"] {
        assert_eq!(far.vault_mark(s).unwrap()["misses"], 1);
    }
    drop(far);
    drop(home);

    let home = home_with(&["notes", "talk"]);
    let far = FarSeat::new(&home, "not-installed");
    for (s, at) in [("first", base), ("second", base + 10_000_000_000)] {
        far.write_mark(s,json!({
            "session":s,"at":at,"harness":"claude-code","log":null,
            "named":true,"place":far.place.to_string(),"runs":"machine far-host\nharness far 10.0.0.7 5",
            "owed":true,"unsure_version":{"harness":"claude-code","native":s,"snapshot":"a".repeat(64),"total":4096}
        }));
    }
    far.start_without_kit("no-import", "import not installed")
        .quiet();
    assert_eq!(far.door.traffic().natives(), ["first"]);
    let first = far.vault_mark("first").unwrap();
    assert_eq!(first["misses"], 0);
    let why = text(&first["missed"]);
    assert!(
        why.contains("gate.no_such_verb") || why.contains("pack.not_installed"),
        "{why}"
    );
    assert!(far.vault_mark("second").unwrap()["missed"].is_null());
}

impl Traffic {
    fn natives(&self) -> Vec<&str> {
        self.asks
            .iter()
            .map(|(args, _)| args.native.as_str())
            .collect()
    }
}

#[test]
fn an_unkept_carried_mark_is_handed_over_again_as_today() {
    let (mut home, room) = resume_after_crash(Recovery::AfterBackoff);
    home.open();
    for (s, prompt, reachable) in [
        ("middle", "resume from mid offset", true),
        ("fallback", "fallback on no ask answer", false),
    ] {
        let far = FarSeat::for_room(&home, s, Some(room.clone()), PIECE);
        let log = Log::heavy(s, prompt, 140);
        let turn = log.begin(&home, &far);
        let offset = if reachable {
            let ack = home.by(
                &far.seat,
                "import.session",
                log.piece(&far.room, &turn, 0..PIECE),
            );
            assert_eq!(ack["next"], PIECE);
            2 * PIECE
        } else {
            log.last_offset()
        };
        let (path, mut kit) = far.kit_mark_file(s).unwrap();
        let name = format!("{s}.jsonl");
        kit["progress"] =
            json!({name:{"snapshot":log.snapshot,"total":log.whole.len(),"offset":offset}});
        kit["owed"] = json!(true);
        kit["open"] = json!(true);
        fs::write(path, kit.to_string()).unwrap();
        far.edit(s, |m| {
            let link = json!({"room":far.room,"turn":turn});
            m["owed"] = json!(true);
            m["links"] = json!([link]);
            m["unsure_version"] = json!({"harness":"claude-code","native":s,
                "snapshot":log.snapshot,"total":log.whole.len(),"link":link});
        });
        if !reachable {
            far.door.override_asks(Some(Override::Drop));
            far.start_without_kit("drops", "ask drops");
            assert_eq!(far.vault_mark(s).unwrap()["misses"], 1);
        }
        far.door.traffic();
        far.start("rehand", "carry the rest").quiet();
        let sent = far.door.traffic().sent;
        if reachable {
            assert!(!sent.iter().any(|p| p.offset == Some(0)));
            assert_eq!(sent.first().and_then(|p| p.offset), Some(PIECE));
        } else {
            assert!(sent.iter().any(|p| p.offset == Some(0)));
            far.door.override_asks(None);
        }
        assert!(far.kit_mark_file(s).is_none());
        let sid = far.turn(&home, log.prompt).1.expect("turn re-linked");
        far.links(&home, &sid, &[&turn]);
    }
}

#[test]
fn every_kind_of_mark_has_a_way_out() {
    let mut home = home_with_import();
    let far = FarSeat::new(&home, "seat-sweep");
    let aged = ago(WAITED_DAYS_SECS + 60);
    let fresh = ago(60);
    far.start_without_kit("seed", "seed machine line");
    let live = text(&far.vault_mark("seed").unwrap()["runs"]).to_owned();
    let machine = live.lines().next().unwrap();
    #[cfg(not(target_os = "macos"))]
    let (present, at_live) = (live.as_str(), || aged);
    // A remote keeper cannot be live seven days after its last beat.
    #[cfg(target_os = "macos")]
    let remote = format!(
        "{machine}\nharness far sshd\n{}",
        crate::mac_session::KEEPER
    );
    #[cfg(target_os = "macos")]
    let (present, at_live) = (remote.as_str(), || ago(0));
    let dead = format!("{machine}\nharness 999999999/1");
    let unknown = format!("{machine}\nharness far 10.0.0.7 5");
    for folder in [SESSION_LOGS, OPEN_TURNS] {
        fs::remove_file(far.path("seed", folder)).unwrap();
    }
    let base = |s: &str, at: u64, runs: &str, owed: bool| {
        json!({
            "session":s,"at":at,"log":null,"named":true,"place":far.place.to_string(),"runs":runs,"owed":owed
        })
    };
    let local = |s: &str, at: u64, runs: &str, owed: bool| {
        let mut mark = base(s, at, runs, owed);
        mark["log"] = json!(far.log(s));
        mark
    };
    let probe = |s: &str| far.start_without_kit(s, "sweep marks");

    let s = "carried-kept";
    Log::heavy(s, "sweep kept", 120).lost_reply(&home, &far, Commit::AfterDisconnect);
    far.remove_kit_mark(s);
    probe("clear-kept").quiet();
    assert!(far.vault_mark(s).is_none());

    let s = "carried-waiting";
    let (_, sid) =
        Log::heavy(s, "sweep backoff expire", 120).lost_reply(&home, &far, Commit::AfterDisconnect);
    erase_session(&mut home, &sid);
    far.remove_kit_mark(s);
    for i in 1..=3 {
        probe(&format!("try-{i}"));
    }
    far.door.traffic();
    probe("waits");
    assert!(far.door.traffic().asks.is_empty());
    far.edit(s, |m| m["at"] = json!(aged));
    probe("expire-while-waiting");
    assert!(far.vault_mark(s).is_none());

    let s = "carried-owed";
    far.write_mark(s, base(s, aged, &unknown, true));
    assert!(probe("expire-owed").err.contains("did not come in 7 days"));
    assert!(far.vault_mark(s).is_none());

    let s = "carried-open";
    let open = far.path(s, OPEN_TURNS);
    let body = format!(
        "{s}\n{fresh}\n1/1\n{unknown}\nroom {}\nturn t-open-7\n",
        text(&far.room)
    );
    fs::create_dir_all(open.parent().unwrap()).unwrap();
    fs::write(&open, &body).unwrap();
    far.write_mark(s, base(s, fresh, &unknown, false));
    far.door.traffic();
    probe("fresh-open");
    assert!(far.door.traffic().asks.is_empty() && far.vault_mark(s).is_some());
    far.edit(s, |m| m["at"] = json!(aged));
    probe("expire-open");
    assert!(far.vault_mark(s).is_none());
    assert_eq!(
        fs::read_to_string(&open).unwrap(),
        body,
        "expiry cannot close a turn"
    );
    fs::remove_file(open).unwrap();

    let s = "local-unnamed";
    let mut mark = local(s, fresh, &dead, false);
    mark["named"] = json!(false);
    far.write_mark(s, mark);
    assert!(!probe("remove-unnamed").err.contains(s));
    assert!(far.vault_mark(s).is_none());

    let s = "local-absent";
    far.write_mark(s, local(s, fresh, &dead, true));
    probe("absent-fresh");
    assert!(far.vault_mark(s).is_some());
    far.edit(s, |m| m["at"] = json!(aged));
    assert!(probe("absent-old").err.contains("did not come in 7 days"));
    assert!(far.vault_mark(s).is_none());
    let s = "absent-unknown";
    far.write_mark(s, local(s, aged, &unknown, true));
    assert!(
        probe("expire-unknown")
            .err
            .contains("did not come in 7 days")
    );
    assert!(far.vault_mark(s).is_none());
    let s = "absent-live";
    far.write_mark(s, local(s, at_live(), present, true));
    probe("live-absent-stays");
    assert!(far.vault_mark(s).is_some());
    far.edit(s, |m| {
        m["runs"] = json!(dead);
        m["at"] = json!(aged);
    });
    probe("gone-absent-removed");
    assert!(far.vault_mark(s).is_none());

    for (s, owed, tag) in [("local-present", true, "c"), ("hybrid", false, "d")] {
        fs::write(far.log(s), claude_exchange(s, 0, "local q", "local a")).unwrap();
        let mut mark = local(s, fresh, &dead, owed);
        mark["unsure_version"] =
            json!({"harness":"claude-code","native":s,"snapshot":tag.repeat(64),"total":128});
        if owed {
            mark["misses"] = json!(3);
            mark["tried"] = json!(ago(0));
        }
        far.write_mark(s, mark);
        far.door.traffic();
        if owed {
            probe("local-waits");
            assert!(far.door.traffic().sent.is_empty() && far.vault_mark(s).is_some());
            far.edit(s, |m| m["tried"] = json!(ago(200)));
        }
        probe(&format!("land-{s}")).quiet();
        assert!(!far.door.traffic().sent.is_empty());
        assert!(far.vault_mark(s).is_none());
    }

    let s = "local-unknown";
    fs::write(far.log(s), claude_exchange(s, 0, "unknown q", "unknown a")).unwrap();
    far.write_mark(s, local(s, fresh, &unknown, true));
    probe("stamp").quiet();
    assert_eq!(far.vault_mark(s).unwrap()["owed"], false);
    far.edit(s, |m| m["at"] = json!(aged));
    probe("remove-aged").quiet();
    assert!(far.vault_mark(s).is_none());

    let s = "local-live";
    fs::write(far.log(s), claude_exchange(s, 0, "live q", "live a")).unwrap();
    far.write_mark(s, local(s, at_live(), present, true));
    probe("land-live").quiet();
    assert_eq!(far.vault_mark(s).unwrap()["owed"], false);
    far.edit(s, |m| {
        m["runs"] = json!(dead);
        m["at"] = json!(aged);
    });
    probe("clean-dead");
    assert!(far.vault_mark(s).is_none());

    let s = "local-open";
    fs::write(
        far.log(s),
        claude_exchange(s, 0, "open turn 15c", "open reply 15c"),
    )
    .unwrap();
    far.start_without_kit(s, "open turn 15c");
    let path = far.path(s, OPEN_TURNS);
    let body = fs::read_to_string(&path).expect("real open turn mark");
    assert!(body.contains(&live), "{body}");
    fs::write(&path, body.replace(&live, &unknown)).unwrap();
    far.write_mark(s, local(s, fresh, &unknown, true));
    far.door.traffic();
    probe("open-untouched");
    assert!(far.door.traffic().sent.is_empty() && far.vault_mark(s).is_some());
    let mut lines: Vec<_> = body
        .replace(&live, &dead)
        .lines()
        .map(str::to_owned)
        .collect();
    lines[1] = ago(HARNESS_GONE_GRACE_SECONDS + 5).to_string();
    fs::write(&path, lines.join("\n") + "\n").unwrap();
    far.edit(s, |m| m["runs"] = json!(dead));
    far.door.traffic();
    probe("recover-dead");
    assert!(!far.door.traffic().sent.is_empty());
    assert!(!path.try_exists().unwrap());
    assert!(far.vault_mark(s).is_none());

    for (s, pending) in [("own-pending", true), ("own-settled", false)] {
        if pending {
            Log::heavy(s, "own a3 kept", 120).lost_reply(&home, &far, Commit::AfterDisconnect);
            far.remove_kit_mark(s);
            far.door.traffic();
            far.start_without_kit(s, "own start runs a3").quiet();
            assert!(!far.door.traffic().asks.is_empty());
            assert!(far.vault_mark(s).unwrap()["unsure_version"].is_null());
        } else {
            far.write_mark(s, base(s, fresh, &unknown, false));
            far.start_without_kit(s, "own start keeps mark");
            assert!(far.vault_mark(s).is_some());
        }
        fs::remove_file(far.path(s, OPEN_TURNS)).unwrap();
        far.edit(s, |m| {
            m["log"] = Value::Null;
            m["runs"] = json!(unknown);
            m["owed"] = json!(false);
            m["links"] = json!([]);
        });
        probe(&format!("remove-{s}"));
        assert!(far.vault_mark(s).is_none());
    }
}
