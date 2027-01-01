//! A seat's own session goes into the vault at each end, and at the next start when an end was missed (row
//! `seat-ingests-at-end-and-next-start`). The real program runs its hooks at a real vault. One thing stands in: the
//! neighbouring service. The door the hooks are told of is a scratch socket that passes every line on to the vault's
//! own door, but for `import.session`, which it records and answers as that service is to.

use core_pack_api::base::hex;
use host_node::hook::{
    AS_VAR, ENDED_WITHOUT_END_MARK, HARNESS_GONE_GRACE_SECONDS, NOT_KEPT_WHOLE, OPEN_TURNS,
    PLACE_VAR, ROOM_VAR, SESSION_LOGS, SESSION_VAR, TRANSCRIPT, TRANSCRIPT_UNREAD, UNREAD, WROTE,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const ONEIRON: &str = env!("CARGO_BIN_EXE_oneiron");
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// The harness of a killed session, as its marks name it: no process of this machine.
const GONE: &str = "999999999/1";
/// How long the vault lets a hook keep its harness waiting: enough on a busy machine, and little while a test waits it
/// out.
const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_secs(20);
/// How long the vault itself may keep one hook waiting, in milliseconds, before what comes of the hook says more of a
/// busy machine than of the hook: half of what a start waits before it knows what its vault allows.
const SLOW: u64 = 5_000;

/// Another harness, as a mark names it, which lives all the while: the process that runs these tests.
#[cfg(target_os = "linux")]
fn another_harness() -> String {
    let process = std::os::unix::process::parent_id();
    let stat = fs::read_to_string(format!("/proc/{process}/stat")).unwrap();
    let (_, facts) = stat.rsplit_once(") ").unwrap();
    let started = facts.split(' ').nth(19).unwrap();
    format!("{process}/{started}")
}

#[cfg(not(target_os = "linux"))]
fn another_harness() -> String {
    // Without /proc the hook can verify liveness only by a foreign server’s recent beat.
    "far sshd\nkept by 1234/1 other-machine -".into()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// One `import.session` as it came: the contract's fields and no other.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sent {
    harness: String,
    native: String,
    parent: Option<String>,
    bytes: Vec<u8>,
    snapshot: Option<String>,
    offset: Option<usize>,
    total: Option<usize>,
    room: Option<String>,
    turn: Option<String>,
    project: Option<String>,
    actor: Option<String>,
}

/// The line of a [`Sent`], read as what it is: four million numbers make no tree of values.
#[derive(Deserialize)]
struct Importing {
    id: Value,
    params: Handed,
}

#[derive(Deserialize)]
struct Handed {
    args: Sent,
}

/// What the service keeps of one session.
#[derive(Clone, Debug, Default)]
struct Kept {
    id: String,
    parent: Option<String>,
    bytes: Vec<u8>,
    links: Vec<(String, String)>,
    /// What each whole log it was handed added.
    added: Vec<usize>,
}

/// The neighbouring service: a session is one by its harness and native id, a message is a whole line.
#[derive(Default)]
struct Service {
    sent: Vec<Sent>,
    kept: BTreeMap<(String, String), Kept>,
    pieces: BTreeMap<String, Vec<u8>>,
}

impl Service {
    fn take(&mut self, sent: Sent) -> Value {
        self.sent.push(sent.clone());
        let mut bytes = sent.bytes;
        if let (Some(version), Some(offset), Some(total)) = (sent.snapshot, sent.offset, sent.total)
        {
            let got = self.pieces.entry(version).or_default();
            if offset == got.len() {
                got.append(&mut bytes);
            }
            if got.len() < total {
                // Past what an earlier hook gave of this version already.
                return json!({"next": got.len()});
            }
            bytes.clone_from(got);
        }
        let id = format!("session-{:04}", self.kept.len());
        let kept = self.kept.entry((sent.harness, sent.native)).or_default();
        if kept.id.is_empty() {
            (kept.id, kept.parent) = (id, sent.parent);
        }
        let lines = |bytes: &[u8]| -> Vec<Vec<u8>> {
            let lines = bytes.split_inclusive(|b| *b == b'\n');
            let whole = lines.filter(|line| line.ends_with(b"\n"));
            whole.map(<[u8]>::to_vec).collect()
        };
        let (old, new) = (lines(&kept.bytes), lines(&bytes));
        let news = new.iter().enumerate();
        let added = news.filter(|(n, line)| old.get(*n) != Some(line)).count();
        kept.bytes = bytes;
        kept.added.push(added);
        if let (Some(room), Some(turn)) = (sent.room, sent.turn)
            && !kept.links.contains(&(room.clone(), turn.clone()))
        {
            kept.links.push((room, turn));
        }
        json!({"session": kept.id, "added": added})
    }
}

/// What becomes of an `import.session` at the door.
#[derive(Clone, Copy, PartialEq)]
enum Import {
    Taken,
    /// The vault's own answer: it links no such verb.
    Older,
    Refused,
    /// It never answers.
    Silent,
    /// It takes the first piece of a log, and then answers no more.
    Cut,
}

struct Door {
    at: PathBuf,
    vault: PathBuf,
    person: String,
    import: Mutex<Import>,
    /// A post lands in the vault, and its answer never comes back.
    post_unheard: AtomicBool,
    posts: AtomicUsize,
    /// How long the vault itself has kept the hook that runs waiting, in milliseconds.
    waited: AtomicU64,
    service: Mutex<Service>,
    over: AtomicBool,
}

impl Door {
    fn open(at: PathBuf, vault: PathBuf, person: &str) -> Arc<Door> {
        let listener = UnixListener::bind(&at).unwrap();
        let door = Arc::new(Door {
            at,
            vault,
            person: person.into(),
            import: Mutex::new(Import::Taken),
            post_unheard: AtomicBool::default(),
            posts: AtomicUsize::default(),
            waited: AtomicU64::default(),
            service: Mutex::default(),
            over: AtomicBool::default(),
        });
        let serving = Arc::clone(&door);
        thread::spawn(move || {
            for line in listener.incoming().map_while(Result::ok) {
                if serving.over.load(Ordering::SeqCst) {
                    break;
                }
                let door = Arc::clone(&serving);
                thread::spawn(move || door.serve(line));
            }
        });
        door
    }

    fn serve(&self, mut hook: UnixStream) -> Option<()> {
        let asked = BufReader::new(hook.try_clone().ok()?);
        for line in asked.lines().map_while(Result::ok) {
            let import = *self.import.lock().unwrap();
            let importing = line.contains(r#""verb":"import.session""#);
            let answer = if importing && import != Import::Older {
                self.import(&line, import)?
            } else {
                let answer = self.vault_says(&line)?;
                // One call, or one of several told together.
                let posts = line.matches(r#""verb":"talk.turn.post""#).count();
                self.posts.fetch_add(posts, Ordering::SeqCst);
                if posts > 0 && self.post_unheard.load(Ordering::SeqCst) {
                    return self.hold();
                }
                answer
            };
            hook.write_all(answer.as_bytes()).ok()?;
        }
        Some(())
    }

    /// The vault's own answer, with the time it takes counted while it is waited for.
    fn vault_says(&self, line: &str) -> Option<String> {
        let mut since = Instant::now();
        let mut vault = UnixStream::connect(&self.vault).ok()?;
        vault.write_all(format!("{line}\n").as_bytes()).ok()?;
        let look = Some(Duration::from_millis(100));
        vault.set_read_timeout(look).ok()?;
        let (mut vault, mut answer) = (BufReader::new(vault), Vec::new());
        loop {
            let read = vault.read_until(b'\n', &mut answer);
            let waited = u64::try_from(since.elapsed().as_millis()).unwrap();
            self.waited.fetch_add(waited, Ordering::SeqCst);
            since = Instant::now();
            match read {
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                read => return read.ok().map(|_| text(&answer)),
            }
        }
    }

    /// The service's own answer to an `import.session`.
    fn import(&self, line: &str, import: Import) -> Option<String> {
        let Importing { id, params } = serde_json::from_str(line).unwrap();
        let mut answer = json!({"jsonrpc": "2.0", "id": id});
        let mut service = self.service.lock().unwrap();
        if import == Import::Refused {
            answer["error"] = json!({"code": -32000, "message": "not now",
                "data": {"word": "import.not_taken"}});
        } else if import == Import::Taken || import == Import::Cut && service.pieces.is_empty() {
            let output = service.take(params.args);
            answer["result"] = json!({"answer": "done", "output": output,
                "receipt": {"actor": {"kind": "Person", "id": self.person}}});
        } else {
            drop(service);
            return self.hold();
        }
        Some(format!("{answer}\n"))
    }

    /// Keeps the line open and says nothing on it.
    fn hold<T>(&self) -> Option<T> {
        while !self.over.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(20));
        }
        None
    }

    fn does(&self, import: Import) {
        *self.import.lock().unwrap() = import;
    }

    /// Every `import.session` since the last look.
    fn sent(&self) -> Vec<Sent> {
        std::mem::take(&mut self.service.lock().unwrap().sent)
    }

    fn kept(&self, harness: &str, native: &str) -> Kept {
        let service = self.service.lock().unwrap();
        let kept = service.kept.get(&(harness.into(), native.into()));
        kept.unwrap_or_else(|| panic!("nothing kept of {harness} {native}: {:?}", service.kept))
            .clone()
    }

    fn posts(&self) -> usize {
        self.posts.load(Ordering::SeqCst)
    }
}

/// A vault that the real program made and runs, with a person who owns it.
struct Vault {
    dir: tempfile::TempDir,
    place: String,
    person: String,
    host: Option<Child>,
    seats: AtomicUsize,
    /// It kept a hook waiting for longer than [`SLOW`].
    slow: AtomicBool,
}

impl Vault {
    fn new() -> Vault {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault {
            dir,
            place: String::new(),
            person: String::new(),
            host: None,
            seats: AtomicUsize::default(),
            slow: AtomicBool::default(),
        };
        let (data, keys) = (vault.path("vault"), vault.path("keys"));
        let made = Command::new(ONEIRON)
            .arg("make")
            .args([&data, &keys])
            .args(["--first-person", "Ann"])
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", text(&made.stderr));
        vault.place = Vault::draw_place();
        let host = Command::new(ONEIRON)
            .arg("run")
            .args([&data, &keys])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        vault.host = Some(host);
        let since = Instant::now();
        while UnixStream::connect(vault.door()).is_err() {
            assert!(since.elapsed() < Duration::from_secs(60), "no door");
            thread::sleep(Duration::from_millis(20));
        }
        for pack in ["notes", "talk"] {
            assert_eq!(vault.owner(&["install", pack])["answer"], "done");
        }
        vault.lets_hooks_wait(LONG);
        let person = vault.owner(&["status"])["first_person"].clone();
        vault.person = person.as_str().unwrap().into();
        vault
    }

    fn lets_hooks_wait(&self, limit: Duration) {
        let set = json!({"key": "board.start.deadline_ms", "place": "Vault",
            "value": {"Int": limit.as_millis()}});
        self.call(&self.place, "setting.set", &set.to_string());
    }

    fn draw_place() -> String {
        let place = Command::new(ONEIRON).arg("id").output().unwrap();
        text(&place.stdout).trim().into()
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn door(&self) -> PathBuf {
        self.path("keys").join("door")
    }

    fn owner(&self, args: &[&str]) -> Value {
        let mut program = Command::new(ONEIRON);
        let out = program
            .args(args)
            .env("ONEIRON_DOOR", self.door())
            .env_remove(AS_VAR)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {}", text(&out.stderr));
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn call(&self, place: &str, verb: &str, args: &str) -> Value {
        let mut answer = self.owner(&["call", verb, "--place", place, args]);
        assert_eq!(answer["answer"], "done", "{verb}: {answer}");
        answer["output"].take()
    }

    /// A key folder that speaks as the vault's first person.
    fn key(&self, name: &str) -> PathBuf {
        let folder = self.path(name);
        let at = folder.to_str().unwrap();
        let made = self.owner(&["key", "new", at, "--person", &self.person]);
        let raw = made["args_raw"].as_str().unwrap();
        let enrol = [
            "call",
            "people.enrol_key",
            "--call",
            name,
            "--args-raw",
            raw,
        ];
        let held = self.owner(&enrol);
        if held["answer"] == "held" {
            let asks = self.call(&self.place, "checkin.open_asks", "null");
            for ask in asks.as_array().unwrap() {
                let yes = json!({"ask": ask["ask"], "reply": "ApproveOnce",
                    "proof": "ConfirmByHand", "effect": ask["effect"]});
                self.call(&self.place, "checkin.answer", &yes.to_string());
            }
        }
        let since = Instant::now();
        while self.owner(&enrol)["answer"] != "done" {
            assert!(since.elapsed() < Duration::from_secs(60), "no key");
            thread::sleep(Duration::from_millis(50));
        }
        folder
    }

    /// A seat of its own, with a place, its room and a door: `key` is copied, so that its marks are its alone.
    fn seat(&self, name: &str, key: Option<&Path>) -> Seat<'_> {
        let nth = self.seats.fetch_add(1, Ordering::SeqCst);
        let home = self.path(&format!("{name}-{nth}"));
        fs::create_dir_all(home.join("logs")).unwrap();
        fs::write(home.join("machine-id"), "local-seat").unwrap();
        let folder = key.map(|key| {
            let folder = home.join("key");
            let copy = Command::new("cp").arg("-a").args([key, &folder]).status();
            assert!(copy.unwrap().success());
            folder
        });
        let place = Vault::draw_place();
        let room = self.call(&place, "scope.make_room", "null");
        Seat {
            vault: self,
            folder,
            place,
            room: room.as_str().unwrap().into(),
            door: Door::open(home.join("door"), self.door(), &self.person),
            home,
        }
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        if let Some(mut host) = self.host.take() {
            let _ = host.kill();
            let _ = host.wait();
        }
    }
}

#[derive(Debug)]
struct Ran {
    out: String,
    err: String,
    took: Duration,
}

struct Seat<'v> {
    vault: &'v Vault,
    folder: Option<PathBuf>,
    place: String,
    room: String,
    home: PathBuf,
    door: Arc<Door>,
}

impl Drop for Seat<'_> {
    fn drop(&mut self) {
        self.door.over.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.door.at);
    }
}

impl Seat<'_> {
    /// The words that run a hook of the seat; the bindings stand on the line, as an unqualified local hook has them.
    fn words(&self, event: &str) -> Vec<String> {
        let mut words = vec![ONEIRON.to_string()];
        if let Some(folder) = &self.folder {
            words.extend(["--as".into(), folder.display().to_string()]);
        }
        let bound = ["--room", &self.room, "--place", &self.place];
        words.extend(["hook", event].into_iter().chain(bound).map(String::from));
        words
    }

    fn run(&self, words: &[String], input: &str, env: &[(&str, &str)]) -> Ran {
        let since = Instant::now();
        self.door.waited.store(0, Ordering::SeqCst);
        let mut hook = Command::new(&words[0]);
        hook.args(&words[1..])
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", self.home.display()))
            .env("HOME", &self.home)
            .env("ONEIRON_MACHINE_ID_PATH", self.home.join("machine-id"))
            .env("ONEIRON_DOOR", &self.door.at)
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut hook = hook.spawn().unwrap();
        let mut stdin = hook.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
        drop(stdin);
        let out = hook.wait_with_output().unwrap();
        let (out, err) = (out.status, (text(&out.stdout), text(&out.stderr)));
        assert_eq!(
            out.code(),
            Some(0),
            "a hook never blocks its harness: {err:?}"
        );
        let (out, err) = err;
        let took = since.elapsed();
        if self.door.waited.load(Ordering::SeqCst) > SLOW {
            self.vault.slow.store(true, Ordering::SeqCst);
        }
        Ran { out, err, took }
    }

    fn hook(&self, event: &str, input: &Value) -> Ran {
        self.run(&self.words(event), &input.to_string(), &[])
    }

    /// A prompt in `session`, whose log is to lie at `log`.
    fn start(&self, session: &str, log: Option<&Path>, asked: &str) -> Ran {
        let mut event =
            json!({"hook_event_name": "UserPromptSubmit", "session_id": session, "prompt": asked});
        if let Some(log) = log {
            event["transcript_path"] = json!(log);
        }
        self.hook("start", &event)
    }

    fn stop(&self, session: &str, log: Option<&Path>) -> Ran {
        let mut event = json!({"hook_event_name": "Stop", "session_id": session,
            "last_assistant_message": "the last words alone"});
        if let Some(log) = log {
            event["transcript_path"] = json!(log);
        }
        self.hook("end", &event)
    }

    /// A Stop at a door that keeps it waiting for all the time it has.
    fn stop_in_vain(&self, session: &str, log: &Path) -> Ran {
        self.vault.lets_hooks_wait(SHORT);
        let ran = self.stop(session, Some(log));
        self.vault.lets_hooks_wait(LONG);
        ran
    }

    /// Claude Code's file of `session`, which need not be there yet.
    fn log(&self, session: &str) -> PathBuf {
        self.home.join(format!("logs/{session}.jsonl"))
    }

    fn turns(&self) -> Vec<Value> {
        let args = json!({"room": self.room, "after": null, "rows": 200, "order": "OldestFirst"});
        let args = args.to_string();
        let mut page = self.vault.call(&self.place, "talk.read.room", &args);
        serde_json::from_value(page["turns"].take()).unwrap()
    }

    /// The one turn of the room that holds `words`: its id, its end and its whole text.
    fn turn(&self, words: &str) -> (String, String, String) {
        let turns = self.turns();
        let read = turns.iter().map(|turn| {
            let parts = turn["messages"].as_array().unwrap().iter();
            let whole: String = parts.filter_map(|m| m["text"].as_str()).collect();
            let [id, end] = ["turn", "end"].map(|key| turn[key].as_str().unwrap().to_string());
            (id, end, whole)
        });
        let mut of: Vec<_> = read.filter(|(_, _, whole)| whole.contains(words)).collect();
        assert_eq!(of.len(), 1, "{words}: {turns:#?}");
        of.remove(0)
    }

    /// The import of the folder `from` finds the sessions `natives` as the hooks handed them over, and nothing new.
    fn import_adds_nothing(&self, harness: &str, from: &str, natives: &[&str]) {
        let key = self.folder.as_ref().unwrap().display().to_string();
        let from = self.home.join(from).display().to_string();
        let words = [ONEIRON, "--as", &key, "import", harness, &from].map(String::from);
        let ran = self.run(&words, "", &[]);
        let ids = natives
            .iter()
            .map(|native| self.door.kept(harness, native).id);
        let same = json!({"added": 0, "sessions": ids.collect::<Vec<_>>()});
        assert_eq!(ran.out, format!("{same}\n"), "{ran:?}");
    }

    /// The marks of the sessions whose logs the seat still has to do with.
    fn marks(&self) -> Vec<(PathBuf, Value)> {
        let folder = self.folder.as_ref().unwrap().join(SESSION_LOGS);
        let files = match fs::read_dir(folder) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Vec::new(),
            result => result.expect("read session marks directory"),
        };
        let read = files.map(|entry| {
            let path = entry.expect("read session mark entry").path();
            let mark = fs::read_to_string(&path).unwrap();
            (path, serde_json::from_str(&mark).unwrap())
        });
        read.collect()
    }

    fn mark(&self, session: &str) -> Option<Value> {
        let marks = self.marks().into_iter().map(|(_, mark)| mark);
        marks.into_iter().find(|mark| mark["session"] == session)
    }

    /// The harness of `session` is killed: no end comes, and its marks name a process that is gone. Its start was
    /// past the grace ago, which a harness read from the start's ancestors waits out before another start closes its
    /// turn.
    fn kill(&self, session: &str) {
        self.runs_in(session, GONE);
        let open = self.folder.as_ref().unwrap().join(OPEN_TURNS);
        let open = open.join(hex::encode(session.as_bytes()));
        if let Ok(mark) = fs::read_to_string(&open) {
            let began =
                std::time::SystemTime::now() - Duration::from_secs(HARNESS_GONE_GRACE_SECONDS + 5);
            let began = began.duration_since(std::time::UNIX_EPOCH).unwrap();
            let mut lines: Vec<String> = mark.lines().map(str::to_owned).collect();
            lines[1] = began.as_nanos().to_string();
            fs::write(open, lines.join("\n") + "\n").unwrap();
        }
    }

    /// The marks of `session` name the process `harness` as the one that runs it, and not this one.
    fn runs_in(&self, session: &str, harness: &str) {
        let named = |marked: &str| -> String {
            let lines = marked
                .lines()
                .map(|line| match line.strip_prefix("harness ") {
                    Some(_) => format!("harness {harness}"),
                    None => line.into(),
                });
            lines.collect::<Vec<_>>().join("\n") + "\n"
        };
        for (file, mut mark) in self.marks() {
            if mark["session"] == session {
                mark["runs"] = json!(named(mark["runs"].as_str().unwrap()));
                fs::write(file, mark.to_string()).unwrap();
            }
        }
        let open = self.folder.as_ref().unwrap().join(OPEN_TURNS);
        let open = open.join(hex::encode(session.as_bytes()));
        if let Ok(mark) = fs::read_to_string(&open) {
            fs::write(open, named(&mark)).unwrap();
        }
    }

    /// That the session the service keeps as `id` and the turn that holds `words` name each other, and that the turn
    /// names that session once.
    fn both_ways(&self, kept: &Kept, words: &str) -> String {
        let (turn, _, whole) = self.turn(words);
        let names: Vec<_> = whole
            .lines()
            .filter(|l| l.starts_with(TRANSCRIPT))
            .collect();
        assert_eq!(names, [format!("{TRANSCRIPT}{}", kept.id)], "{whole}");
        assert!(
            kept.links.contains(&(self.room.clone(), turn.clone())),
            "{kept:?}"
        );
        turn
    }
}

/// The most of a log that one call of a far kit carries (`PIECE`, tools/m2/session_event.py).
const FAR_PIECE: usize = 512 * 1024;
/// Every call of a far hook, however many it makes.
const ALL: usize = usize::MAX;

/// The kit of a harness on another machine, whose hook lines run the seat's program through ssh.
struct Far<'s> {
    seat: &'s Seat<'s>,
    words: Vec<String>,
}

impl Seat<'_> {
    /// The far kit of `harness`. In place of ssh stands a script that runs the far command as sshd does, with none of
    /// this side's words, and notes each event that crosses. Past the calls that a hook is let make it passes on half of
    /// an event and is gone, as an ssh that is killed at its work.
    fn far(&self, harness: &str) -> Far<'_> {
        let ssh = self.home.join("ssh");
        let stand_in = r#"#!/usr/bin/python3 -I
import os, subprocess, sys
event = sys.stdin.read()
with open(os.environ["HOME"] + "/crossed", "a+") as crossed:
    crossed.write(event.split("\n")[1] + "\n")
    crossed.seek(0)
    cut = len(crossed.readlines()) > int(os.environ["CALLS"])
line = ["sh", "-c", " ".join(sys.argv[sys.argv.index("vault-host") + 1:])]
far = {"HOME": "/", "PATH": "/usr/bin:/bin", "SSH_CONNECTION": "10.0.0.7 5 10.0.0.1 22"}
ran = subprocess.run(line, input=event[:len(event) // 2] if cut else event, env=far, text=True)
sys.exit(255 if cut else ran.returncode)
"#;
        fs::write(&ssh, stand_in).unwrap();
        fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();
        let (carries, ssh) = (adapter("EVENT"), adapter("SSH"));
        let run = ["python3", "-I", "-c"];
        let mut words = [&run[..], &[&carries], &run, &[&ssh, "vault-host"]].concat();
        let bound = [
            ("ONEIRON_DOOR", self.door.at.to_str().unwrap()),
            (AS_VAR, self.folder.as_ref().unwrap().to_str().unwrap()),
            (PLACE_VAR, &*self.place),
            (ROOM_VAR, &*self.room),
            ("ONEIRON_HARNESS", harness),
        ]
        .map(|(name, value)| format!("{name}={value}"));
        words.extend(bound.iter().map(String::as_str));
        words.extend([ONEIRON, "hook"]);
        Far {
            seat: self,
            words: words.into_iter().map(String::from).collect(),
        }
    }
}

impl Far<'_> {
    /// One hook of the harness, of whose calls the first `calls` cross whole.
    fn hook(&self, verb: &str, event: &Value, calls: usize) -> Ran {
        let _ = fs::remove_file(self.seat.home.join("crossed"));
        let words = [&self.words[..], &[verb.to_string()]].concat();
        let calls = calls.to_string();
        let env = [("CALLS", &*calls)];
        self.seat.run(&words, &event.to_string(), &env)
    }

    /// The events that crossed in the last hook.
    fn crossed(&self) -> Vec<Value> {
        let crossed = fs::read_to_string(self.seat.home.join("crossed")).unwrap();
        let events = crossed.lines();
        events.map(|e| serde_json::from_str(e).unwrap()).collect()
    }

    /// Claude Code's prompt in `session`, whose log lies where [`Seat::log`] has it.
    fn start(&self, session: &str, asked: &str) -> Ran {
        let event = json!({"hook_event_name": "UserPromptSubmit", "session_id": session,
            "prompt": asked, "transcript_path": self.seat.log(session)});
        self.hook("start", &event, ALL)
    }

    /// Its Stop, which leaves the answer to the log.
    fn stop(&self, session: &str, calls: usize) -> Ran {
        let event = json!({"hook_event_name": "Stop", "session_id": session,
            "transcript_path": self.seat.log(session)});
        self.hook("end", &event, calls)
    }

    /// The kit's own mark of `session`, which lies on its machine.
    fn mark(&self, session: &str) -> Option<Value> {
        let seats = self.seat.home.join(".local/state/oneiron");
        let mut seats = fs::read_dir(seats.join(SESSION_LOGS)).unwrap();
        let marks = fs::read_dir(seats.next().unwrap().unwrap().path()).unwrap();
        let mut marks = marks.map(|mark| -> Value {
            serde_json::from_slice(&fs::read(mark.unwrap().path()).unwrap()).unwrap()
        });
        marks.find(|mark| mark["session"] == session)
    }

    /// That no turn of `session` waits for its link in the vault's mark, and no piece of its log in the kit's.
    fn is_settled(&self, session: &str) {
        let vault = self.seat.mark(session).unwrap();
        let owes = [&vault["links"], &vault["unsure"], &vault["owed"]];
        assert_eq!(owes, [&json!([]), &Value::Null, &json!(false)], "{vault}");
        let kit = self.mark(session).unwrap();
        assert_eq!(kit["progress"], json!({}), "{kit}");
    }
}

/// A log of `session` as Claude Code writes it, which takes a far kit two pieces.
fn long(session: &str) -> String {
    let filler = exchange(session, "fill the sacks", &"barley ".repeat(2_000));
    filler.repeat(FAR_PIECE / filler.len() + 1)
}

fn observation(title: &str, words: &str) -> String {
    json!({"kind": "observation", "title": title, "text": words, "tags": [], "about": [],
        "source": "Observed", "written_from": [], "origin": null, "overrides": {}})
    .to_string()
}

/// One exchange as Claude Code writes it: what was asked, a tool's use and result, and what was said.
fn exchange(session: &str, asked: &str, said: &str) -> String {
    let line = |kind: &str, content: Value| {
        json!({"type": kind, "sessionId": session, "message": {"role": kind, "content": content}})
            .to_string()
            + "\n"
    };
    // Spaces, escapes and a letter outside ASCII, as no writer of ours would set them.
    let odd = format!(
        "{{ \"type\":\"progress\",  \"sessionId\":\"{session}\",\"note\":\"\\u00e9 é\" }}\r\n"
    );
    line("user", json!(asked))
        + &line(
            "assistant",
            json!([{"type": "tool_use", "id": "t1", "name": "weigh", "input": {"basket": 9}}]),
        )
        + &odd
        + &line(
            "user",
            json!([{"type": "tool_result", "tool_use_id": "t1", "content": "nine"}]),
        )
        + &line("assistant", json!([{"type": "text", "text": said}]))
}

const A: &str = "11111111-aaaa-4aaa-8aaa-000000000001";
const B: &str = "22222222-bbbb-4bbb-8bbb-000000000002";
const C: &str = "33333333-cccc-4ccc-8ccc-000000000003";

/// MUST PROVE, at a seat with a key folder and at the unqualified local form of the hook: a Stop hands over the whole
/// file, byte for byte, with the harness and the session's id; the room has its normal turn; each names the other.
/// More of the session and another Stop: the same session, and only the tail is new.
fn a_stop_hands_over_the_whole_session(vault: &Vault, key: &Path) {
    for (name, key) in [("keyed", Some(key)), ("local", None)] {
        let seat = vault.seat(name, key);
        let log = seat.log(A);
        let prior = exchange(A, "count the pears", "eight");
        let first = prior.clone() + &exchange(A, "and the apples", "nine");
        fs::write(&log, &prior).unwrap();
        let apples = observation("apples", "The apples lie in the north shed.");
        vault.call(&seat.place, "notes.create", &apples);
        let ran = seat.start(A, Some(&log), "and the apples");
        assert!(ran.out.contains("\"apples\""), "it recalls: {ran:?}");
        assert!(ran.err.is_empty(), "{name}: {ran:?}");
        assert!(
            seat.door.sent().is_empty(),
            "{name}: a start of a new session owes nothing"
        );
        fs::write(&log, &first).unwrap();
        let ran = seat.stop(A, Some(&log));
        assert!(ran.err.is_empty(), "{name}: {ran:?}");

        let sent = seat.door.sent();
        for sent in &sent {
            assert_eq!((&*sent.harness, &*sent.native), ("claude-code", A));
            assert_eq!((&sent.parent, &sent.snapshot), (&None, &None));
            assert!(sent.bytes == first.as_bytes(), "{name}: not the file");
        }
        let kept = seat.door.kept("claude-code", A);
        let turn = seat.both_ways(&kept, "and the apples");
        // One turn, opened by the start and ended as ever, with the last exchange in it.
        assert_eq!(ran.out, format!("kept turn {turn} in room {}\n", seat.room));
        let (_, end, said) = seat.turn("and the apples");
        assert_eq!((seat.turns().len(), &*end), (1, "Complete"));
        assert!(said.contains("nine") && !said.contains("eight"), "{said}");
        // The log goes first, for the turn to name it, and is bound to that turn after the post.
        assert_eq!((&sent[0].room, &sent[0].turn), (&None, &None));
        let last = sent.last().unwrap();
        assert_eq!(last.room.as_deref(), Some(&*seat.room));
        assert_eq!(last.turn.as_deref(), Some(&*turn));
        assert_eq!(last.actor.as_ref(), Some(&vault.person));
        assert_eq!(last.project, None, "the place is in no one project");

        let more = first + &exchange(A, "and the plums", "ten");
        seat.start(A, Some(&log), "and the plums");
        fs::write(&log, &more).unwrap();
        seat.stop(A, Some(&log));
        let grown = seat.door.kept("claude-code", A);
        assert_eq!(grown.id, kept.id);
        assert!(grown.bytes == more.as_bytes());
        // Ten lines, and then the five of the tail; to bind a turn adds none.
        assert_eq!(
            (grown.added[0], grown.added.iter().sum()),
            (10, 15),
            "{:?}",
            grown.added
        );
        let second = seat.both_ways(&grown, "and the plums");
        assert_eq!(grown.links.len(), 2, "links are added, none is replaced");
        assert_ne!(turn, second);
        // Nothing of the log is kept beside it.
        for (_, mark) in seat.folder.iter().flat_map(|_| seat.marks()) {
            let mark = mark.to_string();
            assert!(!mark.contains("pears") && !mark.contains("nine"), "{mark}");
        }
    }
}

/// MUST PROVE: a session killed without an end is taken up by the next start, under its own name, though its file came
/// only after its own start; and a start that cannot hand it over leaves it to the one after.
fn the_next_start_takes_up_a_killed_session(vault: &Vault, key: &Path) {
    let seat = vault.seat("killed", Some(key));
    let log = seat.log(A);
    seat.start(A, Some(&log), "shell the walnuts");
    // Another session of the seat, open in another harness all the while: no start is to touch it.
    seat.start(B, Some(&seat.log(B)), "sweep the shed");
    fs::write(seat.log(B), exchange(B, "sweep the shed", "swept")).unwrap();
    seat.runs_in(B, &another_harness());
    let whole = exchange(A, "shell the walnuts", "half are done");
    fs::write(&log, &whole).unwrap();
    seat.kill(A);

    seat.door.does(Import::Refused);
    let ran = seat.start(C, Some(&seat.log(C)), "press the cider");
    assert!(
        ran.err.contains(A) && ran.err.contains("import.not_taken"),
        "{ran:?}"
    );
    assert_eq!(ran.err.lines().count(), 1, "{ran:?}");
    let closed = seat.turn("shell the walnuts");
    assert_eq!(closed.1, "Complete");
    assert!(closed.2.contains(ENDED_WITHOUT_END_MARK));
    assert_eq!(seat.mark(A).unwrap()["owed"], true, "it stays marked");

    seat.door.does(Import::Taken);
    let ran = seat.start(C, Some(&seat.log(C)), "press the cider");
    assert!(ran.err.is_empty(), "{ran:?}");
    let sent = seat.door.sent();
    assert!(
        sent.iter()
            .all(|sent| sent.native == A && sent.bytes == whole.as_bytes())
    );
    let kept = seat.door.kept("claude-code", A);
    assert_eq!(kept.links, [(seat.room.clone(), closed.0)]);
    assert!(
        seat.mark(A).is_none(),
        "nothing is owed, and its harness is gone"
    );
    assert_eq!(
        seat.mark(B).unwrap()["owed"],
        false,
        "a session inside its turn is left to its end"
    );

    // At a door that takes it at once, the turn that closes a killed session names it as well.
    seat.kill(B);
    seat.start(C, Some(&seat.log(C)), "press the cider");
    seat.both_ways(&seat.door.kept("claude-code", B), "sweep the shed");
    seat.stop(C, None);
}

/// No hook tells that a turn was interrupted, nor that its harness then went on with another session (`/clear`). The
/// next start hands the session that was left over, bound to its turn, which stays open for the session to go on.
fn a_session_its_harness_left_is_taken_up(vault: &Vault, key: &Path) {
    let seat = vault.seat("left", Some(key));
    let log = seat.log(A);
    seat.start(A, Some(&log), "bottle the honey");
    let part = exchange(A, "bottle the honey", "half of the jars");
    fs::write(&log, &part).unwrap();
    let ran = seat.start(B, Some(&seat.log(B)), "label the jars");
    assert!(ran.err.is_empty(), "{ran:?}");
    let (turn, end, _) = seat.turn("bottle the honey");
    if cfg!(target_os = "linux") {
        let kept = seat.door.kept("claude-code", A);
        assert!(kept.bytes == part.as_bytes());
        assert_eq!(kept.links, [(seat.room.clone(), turn.clone())]);
    } else {
        // Only a common PID and start time prove that /clear left this session.
        assert!(seat.door.sent().is_empty());
        let runs = seat.mark(A).unwrap()["runs"].take();
        assert!(
            runs.as_str()
                .unwrap()
                .lines()
                .any(|line| line == "harness -"),
            "{runs}"
        );
    }
    assert_eq!(end, "Incomplete", "a log that is handed over ends no turn");

    // Once: what is written after that is for the session's own next hook, or for a start after its harness is gone.
    let grew = format!("{part}{{\"type\":\"progress\",\"sessionId\":\"{A}\",\"note\":\"more\"}}\n");
    fs::write(&log, &grew).unwrap();
    seat.door.sent();
    seat.start(B, Some(&seat.log(B)), "label the lids");
    assert!(seat.door.sent().is_empty());
    seat.start(A, Some(&log), "bottle the rest");
    let whole = grew + &exchange(A, "bottle the rest", "all of the jars");
    fs::write(&log, &whole).unwrap();
    seat.stop(A, Some(&log));
    let kept = seat.door.kept("claude-code", A);
    assert!(kept.bytes == whole.as_bytes());
    assert!(kept.links.contains(&(seat.room.clone(), turn)));
    seat.both_ways(&kept, "bottle the rest");
    assert_eq!(kept.links.len(), 2);
}

/// The same session goes on after its harness was killed; its Stop then names no path, which its start gave. The log is
/// handed over as it stands, inside a line too, and what is written after the last hook goes at the next start.
fn a_session_goes_on_after_it_was_killed(vault: &Vault, key: &Path) {
    let seat = vault.seat("resumed", Some(key));
    // Longer than the ids a mark's file is named after.
    let session = format!("seat-{}", "0123456789".repeat(10));
    let log = seat.home.join("logs/kept-by-another-name.jsonl");
    seat.start(&session, Some(&log), "prune the vines");
    let first = exchange(&session, "prune the vines", "row one");
    fs::write(&log, &first).unwrap();
    seat.kill(&session);
    seat.start(&session, Some(&log), "prune the rest");
    let kept = seat.door.kept("claude-code", &session);
    assert!(kept.bytes == first.as_bytes());
    let cut = seat.turn("prune the vines").0;
    assert_eq!(kept.links, [(seat.room.clone(), cut)]);

    let part = first + &exchange(&session, "prune the rest", "all rows") + r#"{"type":"system","#;
    fs::write(&log, &part).unwrap();
    seat.stop(&session, None);
    let kept = seat.door.kept("claude-code", &session);
    assert!(kept.bytes == part.as_bytes());
    seat.both_ways(&kept, "prune the rest");
    let late = part + "\"note\":1}\n" + &exchange(&session, "sharpen the shears", "sharp");
    fs::write(&log, &late).unwrap();
    seat.kill(&session);
    seat.start(B, None, "rest a while");
    let kept = seat.door.kept("claude-code", &session);
    assert!(kept.bytes == late.as_bytes());
    assert_eq!(kept.links.len(), 2);
    assert!(seat.mark(&session).is_none());

    // The id goes whole, however little of it a line of the room shows.
    let long = format!("seat-{}", "0123456789".repeat(24));
    seat.stop(&long, Some(&log));
    assert!(seat.door.kept("claude-code", &long).bytes == late.as_bytes());
}

/// A vault that does not link the import yet takes the turn as before and fails no hook. The log waits, marked, and the
/// first start after the upgrade hands it over, bound to the turn that was kept without it.
fn an_older_vault_gets_the_log_on_its_upgrade(vault: &Vault, key: &Path) {
    let seat = vault.seat("older", Some(key));
    seat.door.does(Import::Older);
    let log = seat.log(A);
    seat.start(A, Some(&log), "dry the figs");
    fs::write(&log, exchange(A, "dry the figs", "on the racks")).unwrap();
    let note = observation("figs", "Dried figs keep a year.");
    let key = seat.folder.as_ref().unwrap().display().to_string();
    let words = [
        ONEIRON,
        "--as",
        &key,
        "call",
        "notes.create",
        "--place",
        &seat.place,
    ];
    let words: Vec<String> = words.map(String::from).to_vec();
    let written = seat.run(&[words, vec![note]].concat(), "", &[(SESSION_VAR, A)]);
    let written: Value = serde_json::from_str(&written.out).unwrap();
    let ran = seat.stop(A, Some(&log));
    let (turn, end, whole) = seat.turn("dry the figs");
    assert_eq!(ran.out, format!("kept turn {turn} in room {}\n", seat.room));
    assert!(
        ran.err.is_empty(),
        "the mark says it, not the hook: {ran:?}"
    );
    let missed = seat.mark(A).unwrap()["missed"].to_string();
    assert!(missed.contains("gate.no_such_verb"), "{missed}");
    assert_eq!(end, "Complete");
    let note = written["output"]["note"].as_str().unwrap();
    assert!(
        whole.contains(&format!("\n{WROTE}observation {note}")),
        "{whole}"
    );
    assert!(whole.contains("on the racks") && !whole.contains(TRANSCRIPT));

    let posts = seat.door.posts();
    seat.door.does(Import::Taken);
    let ran = seat.start(B, None, "store the figs");
    assert!(ran.err.is_empty(), "{ran:?}");
    let kept = seat.door.kept("claude-code", A);
    assert!(kept.bytes == fs::read(&log).unwrap());
    assert_eq!(kept.links, [(seat.room.clone(), turn)]);
    assert_eq!(seat.mark(A).unwrap()["missed"], Value::Null);
    assert_eq!(
        seat.door.posts(),
        posts + 1,
        "the start tells its own opening alone"
    );
}

/// What the room refuses, or cannot be told, is no reason to lose the log: private words, a transcript that is no
/// JSON lines, a failed stop. The turns stand as each did before.
fn the_log_goes_whatever_the_room_shows(vault: &Vault, key: &Path) {
    let seat = vault.seat("restricted", Some(key));
    let private = "sk-ant-api03-".to_string() + &"Zx9".repeat(31) + "AA";
    let log = seat.log(A);
    seat.start(A, Some(&log), "read the label");
    fs::write(&log, exchange(A, "read the label", &private)).unwrap();
    let ran = seat.stop(A, Some(&log));
    assert_eq!(ran.out, format!("{NOT_KEPT_WHOLE}\n"));
    let kept = seat.door.kept("claude-code", A);
    assert!(kept.bytes == fs::read(&log).unwrap());
    let (turn, end, whole) = seat.turn("read the label");
    assert_eq!((&kept.links[0].1, &*end), (&turn, "Incomplete"));
    assert!(!whole.contains(&private));

    let log = seat.log(B);
    fs::write(&log, b"not JSON\n\xff\xfe\n").unwrap();
    seat.start(B, Some(&log), "read the bark");
    let event = json!({"hook_event_name": "Stop", "session_id": B, "transcript_path": log});
    let ran = seat.hook("end", &event);
    assert!(ran.err.contains(TRANSCRIPT_UNREAD), "{ran:?}");
    let kept = seat.door.kept("claude-code", B);
    assert!(kept.bytes == b"not JSON\n\xff\xfe\n");
    assert_eq!(seat.turn("read the bark").1, "Incomplete");
    seat.both_ways(&kept, "read the bark");

    let log = seat.log(C);
    fs::write(&log, exchange(C, "read the wind", "west")).unwrap();
    seat.start(C, Some(&log), "read the wind");
    let failure = adapter("FAILURE");
    let words = ["python3", "-I", "-c", &failure].map(String::from).to_vec();
    let event = json!({"hook_event_name": "StopFailure", "session_id": C, "transcript_path": log,
        "error": "private to the seat", "last_assistant_message": "no reply"});
    seat.run(
        &[words, seat.words("end")].concat(),
        &event.to_string(),
        &[],
    );
    let kept = seat.door.kept("claude-code", C);
    assert!(kept.bytes == fs::read(&log).unwrap());
    seat.both_ways(&kept, "read the wind");
    let (_, end, whole) = seat.turn("read the wind");
    assert_eq!(end, "Incomplete");
    assert!(!whole.contains("private to") && !whole.contains("no reply"));

    // A log that is not there is said, once, and holds up nothing.
    let gone = "44444444-dddd-4ddd-8ddd-000000000004";
    let ran = seat.stop(gone, Some(&seat.log(gone)));
    assert!(
        ran.out.starts_with("kept turn ") && ran.err.contains("is not there"),
        "{ran:?}"
    );
}

/// The logs of a session's helpers, which have no hook of their own, are sessions with their parent's name; one the
/// vault has as it stands is not told again.
fn helpers_are_children(vault: &Vault, key: &Path) {
    let seat = vault.seat("helpers", Some(key));
    let log = seat.log(A);
    let folder = seat.home.join("logs").join(A).join("subagents/workflows");
    fs::create_dir_all(&folder).unwrap();
    let helper = exchange(A, "go and look", "clover");
    fs::write(folder.join("agent-bee7.jsonl"), &helper).unwrap();
    fs::write(folder.join("journal.jsonl"), "{}\n").unwrap();
    seat.start(A, Some(&log), "ask the bees");
    fs::write(&log, exchange(A, "ask the bees", "they know")).unwrap();
    seat.stop(A, Some(&log));
    let kept = seat.door.kept("claude-code", "agent-bee7");
    assert_eq!(
        (kept.parent.as_deref(), &*kept.bytes),
        (Some(A), helper.as_bytes())
    );
    assert!(kept.links.is_empty());
    seat.door.sent();
    seat.stop(A, Some(&log));
    let sent = seat.door.sent();
    assert!(
        !sent.is_empty() && sent.iter().all(|sent| sent.native == A),
        "{sent:?}"
    );
    seat.import_adds_nothing("claude-code", "logs", &[A, "agent-bee7"]);
}

/// Tells `scenarios` one after another in one vault, each at a seat of its own, and all of them though one fails. One
/// that fails while the machine is too busy for the vault to answer a hook in time says nothing of the hooks: it is
/// told again, twice at most.
fn at_one_vault(scenarios: &[fn(&Vault, &Path)]) {
    let vault = Vault::new();
    let key = vault.key("key");
    let holds = |tell: &fn(&Vault, &Path)| {
        vault.slow.store(false, Ordering::SeqCst);
        let told = || {
            vault.lets_hooks_wait(LONG);
            tell(&vault, &key);
        };
        catch_unwind(AssertUnwindSafe(told)).is_ok()
    };
    let fails = |tell: &&fn(&Vault, &Path)| {
        let again = || vault.slow.load(Ordering::SeqCst) && holds(tell);
        !(holds(tell) || again() || again())
    };
    let failed = scenarios.iter().filter(fails).count();
    assert_eq!(failed, 0, "of {} scenarios", scenarios.len());
}

#[test]
fn each_end_and_the_next_start_hand_the_session_over() {
    let scenarios: [fn(&Vault, &Path); 7] = [
        a_stop_hands_over_the_whole_session,
        the_next_start_takes_up_a_killed_session,
        a_session_its_harness_left_is_taken_up,
        a_session_goes_on_after_it_was_killed,
        an_older_vault_gets_the_log_on_its_upgrade,
        the_log_goes_whatever_the_room_shows,
        helpers_are_children,
    ];
    at_one_vault(&scenarios);
}

/// A door that never answers the import costs the room nothing: the turn is kept within the end's own time, and the
/// next start hands the log over, bound to it.
fn a_silent_import_leaves_the_room_its_turn(vault: &Vault, key: &Path) {
    let seat = vault.seat("silent", Some(key));
    let log = seat.log(A);
    seat.start(A, Some(&log), "ring the bell");
    fs::write(&log, exchange(A, "ring the bell", "rung")).unwrap();
    seat.door.does(Import::Silent);
    let ran = seat.stop_in_vain(A, &log);
    assert!(ran.took < SHORT, "{ran:?}");
    let (turn, end, _) = seat.turn("ring the bell");
    assert_eq!(ran.out, format!("kept turn {turn} in room {}\n", seat.room));
    assert_eq!(end, "Complete");
    assert!(
        ran.err.contains("marked for the seat's next start"),
        "{ran:?}"
    );
    seat.door.does(Import::Taken);
    seat.start(A, Some(&log), "ring it again");
    let kept = seat.door.kept("claude-code", A);
    assert_eq!(kept.links, [(seat.room.clone(), turn)]);
}

/// A log longer than one call goes in pieces that make the identical file. A hook that is cut off between two of them
/// loses none: the next start goes on where the door says it stands, and binds the turn the room has had meanwhile.
fn a_long_log_goes_on_piece_by_piece(vault: &Vault, key: &Path) {
    let seat = vault.seat("long", Some(key));
    let log = seat.log(A);
    let grains = exchange(A, "weigh every grain", &"grain ".repeat(20_000));
    let copies = 5_000_000 / grains.len() + 1;
    let whole = grains.repeat(copies);
    fs::write(&log, grains.repeat(copies - 1)).unwrap();
    seat.start(A, Some(&log), "weigh every grain");
    fs::write(&log, &whole).unwrap();
    seat.door.does(Import::Cut);
    let ran = seat.stop_in_vain(A, &log);
    assert!(ran.took < SHORT, "{ran:?}");
    let turn = seat.turn("weigh every grain").0;
    assert_eq!(ran.out, format!("kept turn {turn} in room {}\n", seat.room));
    let had = seat.door.sent()[0].bytes.len();

    seat.door.does(Import::Taken);
    seat.start(B, None, "sweep the floor");
    let kept = seat.door.kept("claude-code", A);
    assert!(
        kept.bytes == whole.as_bytes(),
        "the pieces do not make the file"
    );
    assert_eq!(kept.links, [(seat.room.clone(), turn)]);
    let sent = seat.door.sent();
    let version = &sent[0].snapshot;
    assert!(version.is_some() && sent.iter().all(|sent| sent.snapshot == *version));
    assert!(sent.iter().all(|sent| sent.total == Some(whole.len())));
    assert_eq!((sent[0].offset, sent[1].offset), (Some(0), Some(had)));
}

/// A post whose answer never came may stand: the next start reads the room, binds the turn that stands there, and
/// posts nothing again.
fn an_unheard_post_is_read_and_not_told_again(vault: &Vault, key: &Path) {
    let seat = vault.seat("unheard", Some(key));
    let log = seat.log(A);
    fs::write(&log, exchange(A, "call the ferry", "it comes")).unwrap();
    seat.door.post_unheard.store(true, Ordering::SeqCst);
    let ran = seat.stop_in_vain(A, &log);
    assert!(
        ran.out.is_empty() && ran.err.contains("not kept in time"),
        "{ran:?}"
    );
    let (turn, ..) = seat.turn("call the ferry");
    assert!(seat.door.kept("claude-code", A).links.is_empty());
    let posts = seat.door.posts();
    seat.door.post_unheard.store(false, Ordering::SeqCst);
    seat.start(B, None, "look at the river");
    let kept = seat.door.kept("claude-code", A);
    assert_eq!(kept.links, [(seat.room.clone(), turn)]);
    seat.both_ways(&kept, "call the ferry");
    assert_eq!(
        seat.door.posts(),
        posts + 1,
        "the start tells its own opening alone"
    );
}

#[test]
fn a_door_that_does_not_answer_loses_neither() {
    let scenarios: [fn(&Vault, &Path); 3] = [
        a_silent_import_leaves_the_room_its_turn,
        a_long_log_goes_on_piece_by_piece,
        an_unheard_post_is_read_and_not_told_again,
    ];
    at_one_vault(&scenarios);
}

/// A text of the Claude kit that travels in its hook lines, as the installer has it.
fn adapter(name: &str) -> String {
    let read =
        "import runpy, sys; print(runpy.run_path('kits/claude/install.py')[sys.argv[1]], end='')";
    let mut python = Command::new("python3");
    let out = python
        .current_dir(ROOT)
        .args(["-I", "-c", read, name])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    text(&out.stdout)
}

/// Antigravity's hooks through the kit's adapter: both events name the conversation and its log, the whole log beside
/// the one they name is handed over under the conversation's own folder, and a later model call starts nothing.
fn antigravity_hands_its_whole_log_over(vault: &Vault, key: &Path) {
    let seat = vault.seat("antigravity", Some(key));
    let kit = fs::read_to_string(format!("{ROOT}/tools/m2/attach.sh")).unwrap();
    let kit = kit.split_once("M2_ANTIGRAVITY_HOOK='").unwrap().1;
    let kit = kit.split_once("'\n").unwrap().0;
    let logs = seat.home.join("brain/brain-7/.system_generated/logs");
    fs::create_dir_all(&logs).unwrap();
    let (cut, whole) = (
        logs.join("transcript.jsonl"),
        logs.join("transcript_full.jsonl"),
    );
    let step = |kind: &str, words: &str| json!({"type": kind, "content": words}).to_string() + "\n";
    let steps = step("USER_INPUT", "graft the pear") + &step("PLANNER_RESPONSE", "grafted");
    let full = steps.clone() + &step("CHECKPOINT", "more than the other holds");
    let send = |event: &str, more: Value| {
        let mut words = ["python3", "-c", kit, event].map(String::from).to_vec();
        let hook = seat.words(event);
        let at = hook.iter().position(|word| word == "hook").unwrap();
        words.extend_from_slice(&hook[..at]);
        let mut input = json!({"conversationId": "brain-7", "rootConversationId": "brain-7",
            "transcriptPath": cut, "lastUserInput": "graft the pear"});
        input
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let bound = [(ROOM_VAR, &*seat.room), (PLACE_VAR, &*seat.place)];
        seat.run(&words, &input.to_string(), &bound)
    };
    send("start", json!({"invocationNum": 0}));
    let mark = seat.mark("brain-7").unwrap();
    assert_eq!(
        (&mark["log"], &mark["harness"]),
        (&json!(cut), &json!("antigravity"))
    );
    let started = seat.turns();
    assert_eq!(send("start", json!({"invocationNum": 1})).out.trim(), "{}");
    assert_eq!(seat.turns(), started, "the first call alone starts");
    fs::write(&cut, steps).unwrap();
    fs::write(&whole, &full).unwrap();
    let ran = send("end", json!({}));
    assert_eq!(ran.out.trim(), r#"{"decision": "stop"}"#);
    let kept = seat.door.kept("antigravity", "brain-7");
    assert_eq!(
        (kept.parent.as_deref(), &*kept.bytes),
        (None, full.as_bytes())
    );
    seat.both_ways(&kept, "graft the pear");
    assert_eq!(seat.turns().len(), 1);
    seat.import_adds_nothing("antigravity", "brain", &["brain-7"]);
}

/// Codex's last hook hands over the rollout and nothing else: no turn is made of it, a helper's rollout is a child of
/// its thread, and another session's rollout is not taken for this one's.
fn codex_hands_its_rollout_over(vault: &Vault, key: &Path) {
    let seat = vault.seat("codex", Some(key));
    let day = seat.home.join("sessions/2026/12/22");
    fs::create_dir_all(&day).unwrap();
    let rollout = |id: &str, more: Value| {
        let log = day.join(format!("rollout-2026-12-22T10-00-00-{id}.jsonl"));
        let mut meta = json!({"id": id});
        meta.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let said =
            json!({"type": "response_item", "payload": {"type": "message", "role": "assistant"}});
        let meta = json!({"type": "session_meta", "payload": meta});
        fs::write(&log, format!("{meta}\n{said}\n")).unwrap();
        log
    };
    let log = rollout(A, json!({}));
    let spawned = json!({"source": {"subagent": {"thread_spawn": {"parent_thread_id": A}}}});
    let helper = rollout(B, spawned);
    let other = rollout(C, json!({}));
    let last = |log: &Path| {
        let event = json!({"session_id": A, "session_log": log}).to_string();
        let ran = seat.run(&seat.words("end"), &event, &[("ONEIRON_HARNESS", "codex")]);
        assert!(ran.out.is_empty(), "{ran:?}");
        ran
    };
    assert!(last(&log).err.is_empty());
    assert!(seat.door.kept("codex", A).bytes == fs::read(&log).unwrap());
    let child = seat.door.kept("codex", B);
    assert_eq!(child.parent.as_deref(), Some(A));
    assert!(child.bytes == fs::read(helper).unwrap());
    assert_eq!(seat.door.sent().len(), 2);
    assert!(last(&log).err.is_empty());
    assert!(
        seat.door.sent().is_empty(),
        "it stands in the vault as it is"
    );
    assert!(last(&other).err.contains("is of the session"));
    assert!(seat.door.sent().is_empty() && seat.turns().is_empty());
    fs::remove_file(other).unwrap();
    seat.import_adds_nothing("codex", "sessions", &[A, B]);
}

/// A kit on another machine reads the log where it lies and sends its bytes on the hook's standard input: no path of
/// it, and no byte of it in a word of a command. It hands over a killed session's log at its own next start.
fn a_far_kit_sends_the_bytes(vault: &Vault, key: &Path) {
    let seat = vault.seat("far", Some(key));
    // In place of ssh: it notes what crosses, and runs the far command as sshd does, with none of this side's words.
    let ssh = seat.home.join("ssh");
    let stand_in = r#"#!/usr/bin/python3 -I
import json, os, subprocess, sys
host = sys.argv.index("vault-host")
event = sys.stdin.read()
with open(os.path.join(os.environ["HOME"], "crossed"), "a") as crossed:
    crossed.write(json.dumps([sys.argv, event]) + "\n")
far = {"HOME": "/", "PATH": "/usr/bin:/bin", "SSH_CONNECTION": "10.0.0.7 5 10.0.0.1 22"}
sys.exit(subprocess.run(["sh", "-c", " ".join(sys.argv[host + 1:])], input=event, env=far, text=True).returncode)
"#;
    fs::write(&ssh, stand_in).unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();
    let (carries, ssh) = (adapter("EVENT"), adapter("SSH"));
    let far = |event: &str, session: &str, prompt: &str, log: &Path| {
        let bound = |name: &str, value: &str| format!("{name}={value}");
        let key = seat.folder.as_ref().unwrap().display().to_string();
        let mut words = [
            "python3",
            "-I",
            "-c",
            &carries,
            "python3",
            "-I",
            "-c",
            &ssh,
            "vault-host",
        ]
        .map(String::from)
        .to_vec();
        words.extend([
            bound("ONEIRON_DOOR", &seat.door.at.display().to_string()),
            bound(AS_VAR, &key),
            bound(PLACE_VAR, &seat.place),
            bound(ROOM_VAR, &seat.room),
            bound("ONEIRON_MODEL", "a seat's model"),
            ONEIRON.into(),
            "hook".into(),
            event.into(),
        ]);
        let name = ["UserPromptSubmit", "Stop"][usize::from(event == "end")];
        let mut input =
            json!({"hook_event_name": name, "session_id": session, "transcript_path": log});
        if event == "start" {
            input["prompt"] = json!(prompt);
        }
        seat.run(&words, &input.to_string(), &[])
    };
    let folder = seat.home.join(".claude/projects/-far");
    fs::create_dir_all(folder.join(A).join("subagents")).unwrap();
    let log = folder.join(format!("{A}.jsonl"));
    let salt = observation("salt", "The salt stands by the door.");
    vault.call(&seat.place, "notes.create", &salt);
    let ran = far("start", A, "salt the cheese", &log);
    assert!(
        ran.out.contains("\"salt\"") && ran.err.is_empty(),
        "{ran:?}"
    );
    let whole = exchange(A, "salt the cheese", "salted on both sides");
    fs::write(&log, &whole).unwrap();
    fs::write(
        folder.join(A).join("subagents/agent-9.jsonl"),
        exchange(A, "fetch salt", "fetched"),
    )
    .unwrap();
    let ran = far("end", A, "", &log);
    // The vault's word that it has the log is the kit's to hear, not the harness's.
    let kept = seat.door.kept("claude-code", A);
    let turn = seat.both_ways(&kept, "salt the cheese");
    assert_eq!(ran.out, format!("kept turn {turn} in room {}\n", seat.room));
    assert!(ran.err.is_empty(), "{ran:?}");
    assert!(kept.bytes == whole.as_bytes());
    assert_eq!(
        seat.door.kept("claude-code", "agent-9").parent.as_deref(),
        Some(A)
    );
    // The event gave no answer: the turn has the last exchange of the log that came with it.
    assert!(
        seat.turn("salt the cheese")
            .2
            .contains("salted on both sides")
    );

    let killed = folder.join(format!("{B}.jsonl"));
    far("start", B, "turn the cheese", &killed);
    let part = exchange(B, "turn the cheese", "half turned");
    fs::write(&killed, &part).unwrap();
    let marks = seat.home.join(".local/state/oneiron/session-logs");
    let marks = fs::read_dir(marks).unwrap().next().unwrap().unwrap().path();
    let mark_of = |session: &str| {
        let files = fs::read_dir(&marks)
            .unwrap()
            .map(|file| file.unwrap().path());
        let mut files = files.map(|file| {
            (
                serde_json::from_slice(&fs::read(&file).unwrap()).unwrap(),
                file,
            )
        });
        files.find(|(mark, _): &(Value, PathBuf)| mark["session"] == session)
    };
    let (mut mark, file) = mark_of(B).unwrap();
    assert!(!mark.to_string().contains("half turned"), "{mark}");
    mark["harness"] = json!([999_999_999, 1.0]);
    fs::write(file, mark.to_string()).unwrap();
    seat.door.does(Import::Refused);
    far(
        "start",
        C,
        "wash the cloth",
        &folder.join(format!("{C}.jsonl")),
    );
    assert!(mark_of(B).is_some(), "the vault does not have it yet");
    seat.door.does(Import::Taken);
    let ran = far(
        "start",
        C,
        "hang the cloth up",
        &folder.join(format!("{C}.jsonl")),
    );
    assert!(
        ran.err.is_empty() && !ran.out.contains("session log kept"),
        "{ran:?}"
    );
    let kept = seat.door.kept("claude-code", B);
    assert!(kept.bytes == part.as_bytes());
    let (turn, end, _) = seat.turn("turn the cheese");
    assert_eq!(kept.links, [(seat.room.clone(), turn)]);
    assert_eq!(end, "Incomplete", "a log that is handed over ends no turn");
    assert!(mark_of(B).is_none() && mark_of(C).is_some());

    // A session that its harness left inside a turn for another one goes as well.
    let left = exchange(C, "hang the cloth up", "it drips");
    fs::write(folder.join(format!("{C}.jsonl")), &left).unwrap();
    far("start", A, "cut the cheese", &log);
    let kept = seat.door.kept("claude-code", C);
    assert!(kept.bytes == left.as_bytes());
    let (turn, end, _) = seat.turn("hang the cloth up");
    assert!(kept.links.contains(&(seat.room.clone(), turn)));
    assert_eq!(end, "Incomplete");
    assert!(mark_of(C).is_none() && mark_of(A).is_some());

    let crossed = fs::read_to_string(seat.home.join("crossed")).unwrap();
    let here = seat.home.join(".claude").display().to_string();
    for line in crossed.lines() {
        assert!(
            !line.contains(&here),
            "a path of the kit's machine crossed: {line}"
        );
        let (words, _): (Vec<String>, String) = serde_json::from_str(line).unwrap();
        assert!(!words.concat().contains("cheese"), "{words:?}");
    }
}

#[test]
fn every_kit_hands_its_own_harness_log_over() {
    let scenarios: [fn(&Vault, &Path); 3] = [
        antigravity_hands_its_whole_log_over,
        codex_hands_its_rollout_over,
        a_far_kit_sends_the_bytes,
    ];
    at_one_vault(&scenarios);
}

/// A cut or damaged far hand-over (truncated unframed carried JSON, truncated framed envelope,
/// bad digest, or malformed carried base64) MUST fail closed: ZERO turns posted in the room and
/// ZERO transcript/base64 bytes leaked.
#[test]
fn a_cut_far_hand_over_posts_nothing_in_the_room() {
    at_one_vault(&[|vault, key| {
        let seat = vault.seat("cut-far", Some(key));
        let private = "private-vault-secret sk-ant-api03-".to_string() + &"Zx9".repeat(31) + "AA";
        let secret_transcript = exchange(A, "keep this private", &private);
        // Produce the exact JSON and framed envelope that tools/m2/session_event.py sends.
        let make = Command::new("python3")
            .args([
                "-I",
                "-c",
                r#"import base64, hashlib, json, sys
b64 = base64.b64encode(sys.argv[2].encode()).decode()
item = {'name': sys.argv[1] + '.jsonl', 'base64': b64}
body = json.dumps({'session_id': sys.argv[1], 'session_log': [item]})
sha = hashlib.sha256(body.encode()).hexdigest()
head = f'[oneiron.carried/1 {len(body.encode())} {sha}]'
nl = chr(10)
framed = head + nl + body + nl + '[/oneiron.carried/1]' + nl
print(json.dumps({'b64': b64, 'body': body, 'framed': framed}))"#,
                A,
                &secret_transcript,
            ])
            .output()
            .unwrap();
        assert!(make.status.success(), "{}", text(&make.stderr));
        let built: Value = serde_json::from_slice(&make.stdout).unwrap();
        let b64 = built["b64"].as_str().unwrap();
        let body = built["body"].as_str().unwrap();
        let framed = built["framed"].as_str().unwrap();
        let b64_prefix = &b64[..b64.len().min(32)];

        // Cut partway through the base64 field in both unframed JSON and framed envelope.
        let cut_unframed = body[..body.len() - b64.len() / 2].to_string();
        let cut_framed = framed[..framed.len() - b64.len() / 2].to_string();
        let mut bad_sha = framed.to_string();
        let at = bad_sha.find("]\n").unwrap() - 1;
        bad_sha.replace_range(
            at..at + 1,
            if &bad_sha[at..at + 1] == "0" {
                "1"
            } else {
                "0"
            },
        );
        let bad_b64 = json!({
            "session_id": A,
            "session_log": [{"name": format!("{A}.jsonl"), "base64": "!!!not-valid-base64!!!"}]
        })
        .to_string();

        for (label, input) in [
            ("cut_unframed", cut_unframed),
            ("cut_framed", cut_framed),
            ("bad_sha", bad_sha),
            ("bad_b64", bad_b64),
        ] {
            let ran = seat.run(&seat.words("end"), &input, &[]);
            assert!(ran.out.is_empty(), "{label}: unexpected stdout {ran:?}");
            assert!(
                !ran.err.is_empty()
                    && !ran.err.contains(b64_prefix)
                    && !ran.err.contains("private-vault-secret")
                    && !ran.err.contains("sk-ant-"),
                "{label}: stderr leaked or empty: {ran:?}"
            );
            assert!(
                seat.turns().is_empty(),
                "{label}: cut far hand-over posted a turn in the room: {:?}",
                seat.turns()
            );
            assert_eq!(seat.door.posts(), 0, "{label}: posted to room");
            assert!(seat.door.sent().is_empty(), "{label}: imported cut bytes");
        }
    }]);
}

/// A long far log delivered across multiple interrupted starts makes forward progress without
/// restarting at byte 0, posts no leaked turns when ssh is cut mid-transfer, lands byte-for-byte
/// intact, and links the session to its room turn.
#[test]
fn a_long_far_log_makes_progress_across_starts() {
    at_one_vault(&[|vault, key| {
        let seat = vault.seat("long-far", Some(key));
        // Stand-in ssh: honors an optional `$HOME/ssh_budget` call counter. Once exhausted, feeds
        // a truncated prefix of stdin to the far command (simulating ssh killed mid-transfer at
        // timeout) and exits non-zero.
        let ssh_bin = seat.home.join("ssh");
        let stand_in = r#"#!/usr/bin/python3 -I
import json, os, subprocess, sys
host = sys.argv.index("vault-host")
event = sys.stdin.read()
home = os.environ["HOME"]
with open(os.path.join(home, "crossed"), "a") as crossed:
    crossed.write(json.dumps([sys.argv, event[:200]]) + "\n")
far = {"HOME": "/", "PATH": "/usr/bin:/bin", "SSH_CONNECTION": "10.0.0.7 5 10.0.0.1 22"}
cmd = ["sh", "-c", " ".join(sys.argv[host + 1:])]
budget_file = os.path.join(home, "ssh_budget")
cut = False
if os.path.exists(budget_file):
    left = int(open(budget_file).read().strip())
    if left <= 0:
        cut = True
    else:
        open(budget_file, "w").write(str(left - 1))
if cut:
    half = max(1, len(event) // 2)
    subprocess.run(cmd, input=event[:half], env=far, text=True)
    sys.exit(255)
sys.exit(subprocess.run(cmd, input=event, env=far, text=True).returncode)
"#;
        fs::write(&ssh_bin, stand_in).unwrap();
        fs::set_permissions(&ssh_bin, fs::Permissions::from_mode(0o700)).unwrap();

        let (carries, ssh) = (adapter("EVENT"), adapter("SSH"));
        let far = |event: &str, session: &str, prompt: &str, log: &Path| {
            let bound = |name: &str, value: &str| format!("{name}={value}");
            let key = seat.folder.as_ref().unwrap().display().to_string();
            let mut words = [
                "python3",
                "-I",
                "-c",
                &carries,
                "python3",
                "-I",
                "-c",
                &ssh,
                "vault-host",
            ]
            .map(String::from)
            .to_vec();
            words.extend([
                bound("ONEIRON_DOOR", &seat.door.at.display().to_string()),
                bound(AS_VAR, &key),
                bound(PLACE_VAR, &seat.place),
                bound(ROOM_VAR, &seat.room),
                bound("ONEIRON_MODEL", "a seat's model"),
                ONEIRON.into(),
                "hook".into(),
                event.into(),
            ]);
            let name = ["UserPromptSubmit", "Stop"][usize::from(event == "end")];
            let mut input =
                json!({"hook_event_name": name, "session_id": session, "transcript_path": log});
            if event == "start" {
                input["prompt"] = json!(prompt);
            }
            seat.run(&words, &input.to_string(), &[])
        };

        let folder = seat.home.join(".claude/projects/-long-far");
        fs::create_dir_all(&folder).unwrap();
        let log_a = folder.join(format!("{A}.jsonl"));
        let log_b = folder.join(format!("{B}.jsonl"));
        let log_c = folder.join(format!("{C}.jsonl"));

        // > 3 * 512 KiB (~1.6 MiB): spans 4 pieces (0, 512 KiB, 1 MiB, 1.5 MiB).
        const PIECE: usize = 512 * 1024;
        let filler = exchange(A, "fill the sacks", &"barley ".repeat(2_000));
        let prior = filler.repeat((3 * PIECE) / filler.len() + 1);
        let mut whole = prior.clone();
        whole.push_str(&exchange(
            A,
            "weigh the heavy sacks",
            "all sixteen hundred kilos weighed",
        ));
        assert!(whole.len() > 3 * PIECE, "len={}", whole.len());

        // Earlier turns already stand in the log before this ask starts.
        fs::write(&log_a, &prior).unwrap();
        // Start A normally (no budget limit).
        let ran = far("start", A, "weigh the heavy sacks", &log_a);
        assert!(ran.err.is_empty(), "{ran:?}");
        fs::write(&log_a, &whole).unwrap();

        let marks_dir = seat.home.join(".local/state/oneiron/session-logs");
        let marks_dir = fs::read_dir(marks_dir)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let mark_of = |session: &str| {
            fs::read_dir(&marks_dir)
                .unwrap()
                .map(|e| e.unwrap().path())
                .map(|p| serde_json::from_slice::<Value>(&fs::read(&p).unwrap()).unwrap())
                .find(|mark| mark["session"] == session)
        };

        // End A: budget 2 allows (1) deferred turn-first Stop and (2) Piece 0; Piece 1 is cut!
        let budget = seat.home.join("ssh_budget");
        fs::write(&budget, "2").unwrap();
        let ran = far("end", A, "", &log_a);
        let (turn_a, end_a, text_a) = seat.turn("weigh the heavy sacks");
        assert_eq!(end_a, "Complete");
        assert!(
            text_a.contains("all sixteen hundred kilos weighed"),
            "{text_a}"
        );
        assert_eq!(
            ran.out,
            format!("kept turn {turn_a} in room {}\n", seat.room)
        );
        assert_eq!(
            seat.turns().len(),
            1,
            "cut piece 1 must not post a leaked turn"
        );
        let sent_0 = seat.door.sent();
        assert_eq!(sent_0.len(), 1, "{sent_0:?}");
        assert_eq!(sent_0[0].offset, Some(0));
        assert_eq!(sent_0[0].bytes.len(), PIECE);
        assert_eq!(sent_0[0].total, Some(whole.len()));
        let mark_a = mark_of(A).expect("mark A persists after partial transfer");
        let own_name = format!("{A}.jsonl");
        assert_eq!(mark_a["progress"][&own_name]["offset"], json!(PIECE));

        // Start B (same harness leaves A): budget 2 allows (1) start B and (2) Piece 1; Piece 2 is cut!
        fs::write(&budget, "2").unwrap();
        let ran = far("start", B, "sweep the quay", &log_b);
        assert!(
            ran.err
                .contains("the carried event is incomplete or damaged: nothing kept")
                && !ran.err.contains("barley"),
            "{ran:?}"
        );
        let sent_1 = seat.door.sent();
        assert_eq!(
            sent_1.len(),
            1,
            "expected only piece 1, not byte 0: {sent_1:?}"
        );
        assert_eq!(
            sent_1[0].offset,
            Some(PIECE),
            "must resume at PIECE instead of restarting from byte 0"
        );
        assert_eq!(sent_1[0].snapshot, sent_0[0].snapshot);
        assert_eq!(
            seat.turns().len(),
            2,
            "cut piece 2 must not post a leaked turn"
        );
        let mark_a = mark_of(A).expect("mark A persists after second partial transfer");
        assert_eq!(mark_a["progress"][&own_name]["offset"], json!(2 * PIECE));

        // Start C (unlimited): resumes at Piece 2 -> Piece 3 (final), lands intact and binds turn_a!
        fs::remove_file(&budget).unwrap();
        let ran = far("start", C, "lock the shed", &log_c);
        assert!(
            ran.err.is_empty()
                && !ran.out.contains("session log kept")
                && !ran.out.contains("session log next"),
            "{ran:?}"
        );
        let sent_2 = seat.door.sent();
        let offsets: Vec<_> = sent_2.iter().map(|s| s.offset).collect();
        assert_eq!(
            offsets,
            vec![Some(2 * PIECE), Some(3 * PIECE)],
            "must resume from 2*PIECE and finish without restarting from byte 0"
        );
        assert!(sent_2.iter().all(|s| s.snapshot == sent_0[0].snapshot));
        let kept = seat.door.kept("claude-code", A);
        assert!(
            kept.bytes == whole.as_bytes(),
            "reassembled far log differs from original"
        );
        assert_eq!(kept.links, [(seat.room.clone(), turn_a)]);
        assert!(
            mark_of(A).is_none(),
            "completed far mark A should be removed"
        );
        assert_eq!(
            seat.turns().len(),
            3,
            "only A, B, and C turns should exist in the room"
        );

        let crossed = fs::read_to_string(seat.home.join("crossed")).unwrap();
        let here = seat.home.join(".claude").display().to_string();
        for line in crossed.lines() {
            assert!(!line.contains(&here), "local path crossed: {line}");
            let (words, head): (Vec<String>, String) = serde_json::from_str(line).unwrap();
            assert!(!words.concat().contains("barley"), "{words:?}");
            assert!(
                head.starts_with("[oneiron.carried/1 "),
                "every far crossing must be framed: {head:?}"
            );
        }
    }]);
}

/// When BOTH initial `import.session` AND `talk.turn.post` go unanswered (with no open turn, so
/// the posted turn has no `transcript:` line), recovery on the next start still finds the posted
/// turn, links session <-> turn, and posts no duplicate turn.
#[test]
fn an_unheard_import_and_post_still_links_session_and_turn() {
    at_one_vault(&[|vault, key| {
        let seat = vault.seat("unheard-both", Some(key));
        let log = seat.log(A);
        fs::write(&log, exchange(A, "cross the ford", "crossed dry")).unwrap();

        // Both import.session and talk.turn.post go unanswered, with no prior open turn.
        seat.door.does(Import::Silent);
        seat.door.post_unheard.store(true, Ordering::SeqCst);
        let ran = seat.stop_in_vain(A, &log);
        assert!(
            ran.out.is_empty() && ran.err.contains("not kept in time"),
            "{ran:?}"
        );
        let (turn, _, whole) = seat.turn("cross the ford");
        assert!(
            !whole.contains(TRANSCRIPT),
            "initial import failed so turn has no transcript line: {whole}"
        );
        assert!(
            seat.door.service.lock().unwrap().kept.is_empty(),
            "import had not landed yet"
        );
        let posts = seat.door.posts();

        // Next start recovers the log and links it to the posted turn without duplicating the turn.
        seat.door.does(Import::Taken);
        seat.door.post_unheard.store(false, Ordering::SeqCst);
        seat.start(B, None, "check the bank");

        let kept = seat.door.kept("claude-code", A);
        assert_eq!(kept.links, [(seat.room.clone(), turn)]);
        assert_eq!(
            seat.door.posts(),
            posts + 1,
            "recovery must not duplicate the turn; only B's opening is posted"
        );
        assert!(seat.mark(A).is_none_or(|m| {
            m["unsure"].is_null()
                && m["unsure_turns"]
                    .as_array()
                    .is_none_or(|items| items.is_empty())
        }));
    }]);
}

/// A far log that was cut between its pieces is handed over by its own session's next start, inside the next turn. The
/// piece that lands it binds every turn that is owed, one that the mark of an older program names by its room alone among
/// them. The door has every byte then, and the prompt after that binds its turn at byte 0.
fn a_cut_far_log_is_bound_to_each_turn_it_owes(vault: &Vault, key: &Path) {
    let seat = vault.seat("far-links", Some(key));
    let far = seat.far("claude-code");
    far.start(A, "sow the barley");
    fs::write(seat.log(A), exchange(A, "sow the barley", "sown")).unwrap();
    far.stop(A, ALL);
    let (file, mut mark) = seat.marks().remove(0);
    (mark["bound"], mark["unsure"]) = (json!([]), json!(seat.room));
    fs::write(file, mark.to_string()).unwrap();

    let prior = long(A);
    fs::write(seat.log(A), &prior).unwrap();
    far.start(A, "reap the barley");
    let whole = prior + &exchange(A, "reap the barley", "reaped");
    fs::write(seat.log(A), &whole).unwrap();
    // The turn and the first piece cross, and the last piece is cut.
    far.stop(A, 2);
    let told = || -> Vec<_> {
        let sent = seat.door.sent().into_iter();
        sent.map(|sent| (sent.offset, sent.turn)).collect()
    };
    told();
    let ran = far.start(A, "thresh the barley");
    assert!(ran.err.is_empty(), "{ran:?}");
    let turn = |asked: &str| Some(seat.turn(asked).0);
    let turns = ["reap the barley", "thresh the barley", "sow the barley"].map(turn);
    assert_eq!(told(), turns.map(|turn| (Some(FAR_PIECE), turn)));
    assert!(seat.door.kept("claude-code", A).bytes == whole.as_bytes());
    far.is_settled(A);

    far.start(A, "grind the barley");
    assert_eq!(told(), [(Some(0), turn("grind the barley"))]);
    far.is_settled(A);
    far.start(B, "bake the bread");
    assert!(far.mark(A).is_none(), "nothing of it is owed");
}

/// The vault's own import, unlike the service that stands in for it, lets the pieces of a version go once it landed. A
/// far end that owes two turns, the first of a prompt that was interrupted, crosses again from byte 0 for the second.
fn the_vaults_own_import_is_bound_to_each_turn(vault: &Vault, key: &Path) {
    // Refused when the scenario is told again, for it is installed then.
    let _ = Command::new(ONEIRON)
        .args(["install", "import"])
        .env("ONEIRON_DOOR", vault.door())
        .env_remove(AS_VAR)
        .output();
    let seat = vault.seat("far-own-import", Some(key));
    // The door passes the import on, and this vault links it.
    seat.door.does(Import::Older);
    let mut far = seat.far("claude-code");
    // The kit's own text but for the size of its pieces: over half a megabyte this door takes seconds.
    let carries = far.words[3].replace("PIECE = 512 * 1024", "PIECE = 4 * 1024");
    assert_ne!(carries, far.words[3]);
    far.words[3] = carries;
    far.start(A, "load the cart");
    far.start(A, "tie it down");
    let two_pieces = exchange(A, "tie it down", &"tight ".repeat(1_000));
    fs::write(seat.log(A), two_pieces).unwrap();
    let ran = far.stop(A, ALL);
    assert!(ran.err.is_empty(), "{ran:?}");
    // The turn, and the two pieces once for each turn that is owed.
    assert_eq!(far.crossed().len(), 5);
    far.is_settled(A);
    let mark = seat.mark(A).unwrap();
    let read = json!({"session": mark["graph"], "after": null, "binding": null, "offset": null});
    let read = vault.call(&seat.place, "talk.read.session", &read.to_string());
    for asked in ["load the cart", "tie it down"] {
        let link = json!({"room": seat.room, "turn": seat.turn(asked).0});
        let links = read["links"].as_array().unwrap();
        assert!(links.contains(&link), "{asked}: {links:?}");
    }
}

#[test]
fn a_long_far_log_binds_multiple_owed_links_and_same_session_recovery() {
    let scenarios: [fn(&Vault, &Path); 2] = [
        a_cut_far_log_is_bound_to_each_turn_it_owes,
        the_vaults_own_import_is_bound_to_each_turn,
    ];
    at_one_vault(&scenarios);
}

/// An event that names the log and nothing else ends no turn. A rollout longer than one far call carries goes in its
/// pieces alone then, and none of it is read as an exchange, though its last line is half written.
#[test]
fn a_long_log_only_codex_rollout_stays_chunked_and_posts_no_spurious_incomplete_turn() {
    at_one_vault(&[|vault, key| {
        let seat = vault.seat("far-codex", Some(key));
        let far = seat.far("codex");
        let rollout = format!("logs/rollout-2026-12-22T10-00-00-{A}.jsonl");
        let log = seat.home.join(rollout);
        let line = |kind: &str, payload: Value| {
            json!({"type": kind, "payload": payload}).to_string() + "\n"
        };
        let said = json!({"type": "message", "role": "assistant", "text": "barley ".repeat(2_000)});
        let said = line("response_item", said);
        let whole = line("session_meta", json!({"id": A}))
            + &said.repeat(FAR_PIECE / said.len() + 1)
            + r#"{"type":"response_item","payl"#;
        fs::write(&log, &whole).unwrap();

        let event = json!({"session_id": A, "session_log": log});
        let ran = far.hook("end", &event, ALL);
        assert!(ran.out.is_empty() && ran.err.is_empty(), "{ran:?}");
        assert!(seat.turns().is_empty() && seat.door.posts() == 0);
        // The first call says that the log is to come, and holds nothing of it.
        let first = json!({"session_id": A, "session_log": {"deferred": true}});
        assert!(far.crossed()[0] == first, "it crossed outside its pieces");
        let sent = seat.door.sent();
        let pieces: Vec<_> = sent.iter().map(|s| (s.offset, s.bytes.len())).collect();
        let rest = whole.len() - FAR_PIECE;
        assert_eq!(pieces, [(Some(0), FAR_PIECE), (Some(FAR_PIECE), rest)]);
        assert!(seat.door.kept("codex", A).bytes == whole.as_bytes());
        far.is_settled(A);
    }]);
}

/// A byte that is no UTF-8 in a long far log leaves the end of its turn unknown, as in a log that lies here: the turn
/// says so and is open no more, and the log is handed over with every byte and bound to it.
#[test]
fn a_long_far_claude_log_with_non_utf8_posts_incomplete_turn_and_settles() {
    at_one_vault(&[|vault, key| {
        let seat = vault.seat("far-unread", Some(key));
        let far = seat.far("claude-code");
        far.start(A, "read the bark");
        let mut whole = long(A).into_bytes();
        // JSON but for that one byte.
        whole.extend(b"{\"type\":\"assistant\",\"message\":{\"content\":\"caf\xe9\"}}\n");
        fs::write(seat.log(A), &whole).unwrap();

        let ran = far.stop(A, ALL);
        assert!(ran.err.contains(TRANSCRIPT_UNREAD), "{ran:?}");
        let (turn, end, text) = seat.turn("read the bark");
        assert_eq!(end, "Incomplete");
        assert!(text.contains(UNREAD), "{text}");
        let open = seat.folder.as_ref().unwrap().join(OPEN_TURNS);
        assert!(!open.join(hex::encode(A.as_bytes())).exists());
        let kept = seat.door.kept("claude-code", A);
        assert!(kept.bytes == whole);
        assert_eq!(kept.links, [(seat.room.clone(), turn)]);
        far.is_settled(A);
    }]);
}

fn open_mark_path(seat: &Seat<'_>, session: &str) -> PathBuf {
    seat.folder
        .as_ref()
        .unwrap()
        .join(OPEN_TURNS)
        .join(hex::encode(session.as_bytes()))
}

fn open_mark_turn(mark_text: &str) -> String {
    mark_text
        .lines()
        .find_map(|line| line.strip_prefix("turn "))
        .unwrap_or_else(|| panic!("no turn line in open mark:\n{mark_text}"))
        .to_owned()
}

fn turn_by_id(seat: &Seat<'_>, id: &str) -> (String, String) {
    let turns = seat.turns();
    let turn = turns
        .iter()
        .find(|t| t["turn"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("turn {id} not in {turns:#?}"));
    let end = turn["end"].as_str().unwrap().to_owned();
    let whole: String = turn["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["text"].as_str())
        .collect();
    (end, whole)
}

fn frame_carried(body: &Value) -> String {
    let out = Command::new("python3")
        .args([
            "-I",
            "-c",
            r#"import hashlib, sys
body = sys.argv[1].encode()
sha = hashlib.sha256(body).hexdigest()
sys.stdout.write(f"[oneiron.carried/1 {len(body)} {sha}]\n{sys.argv[1]}\n[/oneiron.carried/1]\n")"#,
            &body.to_string(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// Row 4 (a): a far start hands the log's name and byte length, for both an opening and a goes-on;
/// a whole carried log with an older row of equal words before the place ties by place and leaves
/// the older row behind.
#[test]
fn a_far_end_with_the_whole_log_ties_by_place_and_leaves_an_older_row_of_equal_words() {
    at_one_vault(&[|vault, key| {
        let seat = vault.seat("far-place", Some(key));
        let far = seat.far("claude-code");
        let log = seat.log(A);
        let older = exchange(A, "check the gauge", "older gauge reading");
        fs::write(&log, &older).unwrap();

        let ran = far.start(A, "check the gauge");
        assert!(ran.err.is_empty(), "{ran:?}");
        let mark_text = fs::read_to_string(open_mark_path(&seat, A)).unwrap();
        assert!(
            mark_text
                .lines()
                .any(|l| l == format!("log far {} {A}.jsonl", older.len())),
            "open mark should record far start place:\n{mark_text}"
        );
        let turn_id = open_mark_turn(&mark_text);

        // Late Stop carrying the whole log holding only the older row of equal words before the
        // place: ties by place (BeforePlace -> OwnTurnOnly) and leaves the open turn untouched.
        let ran = far.stop(A, ALL);
        assert!(ran.err.contains("has no open turn of its own"), "{ran:?}");
        let (end_after_late, text_after_late) = turn_by_id(&seat, &turn_id);
        assert_eq!(end_after_late, "Incomplete", "{text_after_late}");
        assert!(
            !text_after_late.contains("older gauge reading"),
            "{text_after_late}"
        );
        assert!(
            open_mark_path(&seat, A).exists(),
            "open mark must stand after late end before place"
        );
        assert!(
            seat.turns().iter().any(|t| {
                t["turn"].as_str() != Some(turn_id.as_str())
                    && t["messages"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(|m| m["text"].as_str())
                        .collect::<String>()
                        .contains("older gauge reading")
            }),
            "late end should stand as its own turn: {:#?}",
            seat.turns()
        );

        // New exchange after the start place, plus a far goes-on recorded at the new byte offset,
        // then a whole-log Stop: completes `turn_id` with both new parts and leaves the older row.
        let first_fresh = exchange(A, "check the gauge", "first fresh reading");
        let mid = older.clone() + &first_fresh;
        fs::write(&log, &mid).unwrap();
        let goes_on = json!({
            "hook_event_name": "SessionStart",
            "source": "resume",
            "session_id": A,
            "transcript_path": log,
        });
        let ran = far.hook("start", &goes_on, ALL);
        assert!(ran.err.is_empty(), "{ran:?}");
        let mark_after_resume = fs::read_to_string(open_mark_path(&seat, A)).unwrap();
        assert!(
            mark_after_resume
                .lines()
                .any(|l| l == format!("went on log far {} {A}.jsonl", mid.len())),
            "open mark should record far goes-on place:\n{mark_after_resume}"
        );

        let second_fresh = exchange(A, "go on", "second fresh reading");
        let whole = mid + &second_fresh;
        fs::write(&log, &whole).unwrap();
        let ran = far.stop(A, ALL);
        assert!(ran.err.is_empty(), "{ran:?}");
        let (end_final, text_final) = turn_by_id(&seat, &turn_id);
        assert_eq!(end_final, "Complete", "{text_final}");
        assert!(
            text_final.contains("first fresh reading")
                && text_final.contains("second fresh reading"),
            "{text_final}"
        );
        assert!(
            !text_final.contains("older gauge reading"),
            "older row of equal words must not enter the turn:\n{text_final}"
        );
        assert!(!open_mark_path(&seat, A).exists());
        let kept = seat.door.kept("claude-code", A);
        assert!(kept.bytes == whole.as_bytes());
        assert!(kept.links.contains(&(seat.room.clone(), turn_id)));
        far.is_settled(A);
    }]);
}

/// Row 4 (b): a far start with no number (both as the script at c0e55f3648 sends it and when the
/// log is there but not measurable) writes no `log ` line and ends as today.
#[test]
fn a_far_start_with_no_number_ends_as_today() {
    at_one_vault(&[|vault, key| {
        let seat = vault.seat("far-no-num", Some(key));
        let far = seat.far("claude-code");

        // 1. Framed start exactly as session_event.py at c0e55f3648 sends it (no place keys).
        let older = exchange(A, "check the gauge", "older gauge reading");
        fs::write(seat.log(A), &older).unwrap();
        let old_start = frame_carried(&json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": A,
            "prompt": "check the gauge",
            "session_log": [],
        }));
        let ran = seat.run(
            &seat.words("start"),
            &old_start,
            &[("SSH_CONNECTION", "10.0.0.7 5 10.0.0.1 22")],
        );
        assert!(ran.err.is_empty(), "{ran:?}");
        let mark_a = fs::read_to_string(open_mark_path(&seat, A)).unwrap();
        assert!(
            !mark_a.lines().any(|l| l.starts_with("log ")),
            "start without number must write no log line:\n{mark_a}"
        );
        let turn_a = open_mark_turn(&mark_a);
        let ran = far.stop(A, ALL);
        assert!(ran.err.is_empty(), "{ran:?}");
        let (end_a, text_a) = turn_by_id(&seat, &turn_a);
        assert_eq!(end_a, "Complete", "{text_a}");
        assert!(text_a.contains("older gauge reading"), "{text_a}");
        assert!(!open_mark_path(&seat, A).exists());

        // 2. Differing ask after an old-style no-number start: Rule C leaves open mark untouched.
        let old_start_b = frame_carried(&json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": B,
            "prompt": "first ask",
            "session_log": [],
        }));
        let ran = seat.run(
            &seat.words("start"),
            &old_start_b,
            &[("SSH_CONNECTION", "10.0.0.7 5 10.0.0.1 22")],
        );
        assert!(ran.err.is_empty(), "{ran:?}");
        let mark_b_before = fs::read_to_string(open_mark_path(&seat, B)).unwrap();
        let turn_b = open_mark_turn(&mark_b_before);
        fs::write(
            seat.log(B),
            exchange(B, "first ask", "half") + &exchange(B, "other ask", "other reply"),
        )
        .unwrap();
        let ran = far.stop(B, ALL);
        assert!(ran.err.contains("has no open turn of its own"), "{ran:?}");
        assert_eq!(turn_by_id(&seat, &turn_b).0, "Incomplete");
        assert_eq!(
            fs::read_to_string(open_mark_path(&seat, B)).unwrap(),
            mark_b_before,
            "no-number start must leave open mark untouched (never cut)"
        );
        assert!(seat.turn("other reply").2.contains("other ask"));

        // 3. Log exists at transcript_path as a directory (there, not measurable): real script
        // sends no number, open mark has no `log ` line, and end completes as today.
        let unmeasurable = seat.log(C);
        fs::create_dir(&unmeasurable).unwrap();
        let ran = far.start(C, "measure the cask");
        assert!(ran.err.is_empty(), "{ran:?}");
        let crossed = far.crossed();
        assert_eq!(crossed.len(), 1, "{crossed:?}");
        assert_eq!(crossed[0]["session_log"], json!([]));
        assert!(
            crossed[0].get("session_log_bytes").is_none(),
            "unmeasurable log must hand no number: {}",
            crossed[0]
        );
        let mark_c = fs::read_to_string(open_mark_path(&seat, C)).unwrap();
        assert!(
            !mark_c.lines().any(|l| l.starts_with("log ")),
            "unmeasurable start must write no log line:\n{mark_c}"
        );
        let turn_c = open_mark_turn(&mark_c);
        fs::remove_dir(&unmeasurable).unwrap();
        fs::write(
            &unmeasurable,
            exchange(C, "measure the cask", "sixteen liters"),
        )
        .unwrap();
        let ran = far.stop(C, ALL);
        assert!(ran.err.is_empty(), "{ran:?}");
        let (end_c, text_c) = turn_by_id(&seat, &turn_c);
        assert_eq!(end_c, "Complete", "{text_c}");
        assert!(text_c.contains("sixteen liters"), "{text_c}");
    }]);
}

/// Row 4 (c): when the end carries the log under another name than the start named (for example
/// `transcript_full.jsonl` appearing beside `transcript.jsonl`), the unknown changes nothing and
/// tie/words behave as today.
#[test]
fn a_far_start_with_another_name_ends_as_today() {
    at_one_vault(&[|vault, key| {
        let seat = vault.seat("far-other-name", Some(key));
        let far = seat.far("claude-code");

        // 1. Plain match: start records `transcript.jsonl` at length N; before end,
        // `transcript_full.jsonl` appears holding only the row before N. Different name -> Rule C
        // completes the open turn as today.
        let dir_a = seat.home.join("brain/conv-4/.system_generated/logs");
        fs::create_dir_all(&dir_a).unwrap();
        let cut_a = dir_a.join("transcript.jsonl");
        let full_a = dir_a.join("transcript_full.jsonl");
        let older = exchange(A, "check the gauge", "older gauge reading");
        fs::write(&cut_a, &older).unwrap();

        let ran = far.hook(
            "start",
            &json!({
                "hook_event_name": "UserPromptSubmit",
                "session_id": A,
                "prompt": "check the gauge",
                "transcript_path": cut_a,
            }),
            ALL,
        );
        assert!(ran.err.is_empty(), "{ran:?}");
        let crossed = far.crossed();
        assert_eq!(
            crossed[0]["session_log_name"],
            json!("conv-4/.system_generated/logs/transcript.jsonl")
        );
        assert_eq!(crossed[0]["session_log_bytes"], json!(older.len()));
        let mark_a = fs::read_to_string(open_mark_path(&seat, A)).unwrap();
        assert!(
            mark_a.lines().any(|l| {
                l == format!(
                    "log far {} conv-4/.system_generated/logs/transcript.jsonl",
                    older.len()
                )
            }),
            "{mark_a}"
        );
        let turn_a = open_mark_turn(&mark_a);

        fs::write(&full_a, &older).unwrap();
        let ran = far.hook(
            "end",
            &json!({
                "hook_event_name": "Stop",
                "session_id": A,
                "transcript_path": cut_a,
            }),
            ALL,
        );
        assert!(ran.err.is_empty(), "{ran:?}");
        assert_eq!(
            far.crossed()[0]["session_log"][0]["name"],
            json!("conv-4/.system_generated/logs/transcript_full.jsonl")
        );
        let (end_a, text_a) = turn_by_id(&seat, &turn_a);
        assert_eq!(end_a, "Complete", "{text_a}");
        assert!(text_a.contains("older gauge reading"), "{text_a}");
        assert!(!open_mark_path(&seat, A).exists());

        // 2. Differing ask under another name: Rule C leaves the open mark untouched (never cuts).
        let dir_b = seat.home.join("brain/conv-5/.system_generated/logs");
        fs::create_dir_all(&dir_b).unwrap();
        let cut_b = dir_b.join("transcript.jsonl");
        let full_b = dir_b.join("transcript_full.jsonl");
        fs::write(&cut_b, exchange(B, "first ask", "half")).unwrap();
        let ran = far.hook(
            "start",
            &json!({
                "hook_event_name": "UserPromptSubmit",
                "session_id": B,
                "prompt": "first ask",
                "transcript_path": cut_b,
            }),
            ALL,
        );
        assert!(ran.err.is_empty(), "{ran:?}");
        let mark_b_before = fs::read_to_string(open_mark_path(&seat, B)).unwrap();
        let turn_b = open_mark_turn(&mark_b_before);
        fs::write(
            &full_b,
            exchange(B, "first ask", "half") + &exchange(B, "other ask", "other reply"),
        )
        .unwrap();
        let ran = far.hook(
            "end",
            &json!({
                "hook_event_name": "Stop",
                "session_id": B,
                "transcript_path": cut_b,
            }),
            ALL,
        );
        assert!(ran.err.contains("has no open turn of its own"), "{ran:?}");
        assert_eq!(turn_by_id(&seat, &turn_b).0, "Incomplete");
        assert_eq!(
            fs::read_to_string(open_mark_path(&seat, B)).unwrap(),
            mark_b_before,
            "different log name must leave open mark untouched"
        );
        assert!(seat.turn("other reply").2.contains("other ask"));
    }]);
}

/// Row 4 (c): when the start's recorded byte length is beyond the carried log's length, the
/// unknown changes nothing and tie/words behave as today.
#[test]
fn a_far_start_with_a_number_beyond_the_log_ends_as_today() {
    at_one_vault(&[|vault, key| {
        let seat = vault.seat("far-beyond", Some(key));
        let far = seat.far("claude-code");

        // 1. Plain match: log shrinks after start so recorded byte length > carried log length.
        let big =
            exchange(A, "earlier", &"padding ".repeat(80)) + &exchange(A, "check the gauge", "old");
        fs::write(seat.log(A), &big).unwrap();
        let ran = far.start(A, "check the gauge");
        assert!(ran.err.is_empty(), "{ran:?}");
        let mark_a = fs::read_to_string(open_mark_path(&seat, A)).unwrap();
        assert!(
            mark_a
                .lines()
                .any(|l| l == format!("log far {} {A}.jsonl", big.len())),
            "{mark_a}"
        );
        let turn_a = open_mark_turn(&mark_a);

        let small = exchange(A, "check the gauge", "shorter log reply");
        assert!(small.len() < big.len());
        fs::write(seat.log(A), &small).unwrap();
        let ran = far.stop(A, ALL);
        assert!(ran.err.is_empty(), "{ran:?}");
        let (end_a, text_a) = turn_by_id(&seat, &turn_a);
        assert_eq!(end_a, "Complete", "{text_a}");
        assert!(text_a.contains("shorter log reply"), "{text_a}");
        assert!(!open_mark_path(&seat, A).exists());

        // 2. Differing ask with start length beyond carried log length: Rule C leaves mark untouched.
        let big_b = exchange(B, "earlier", &"padding ".repeat(120));
        fs::write(seat.log(B), &big_b).unwrap();
        let ran = far.start(B, "first ask");
        assert!(ran.err.is_empty(), "{ran:?}");
        let mark_b_before = fs::read_to_string(open_mark_path(&seat, B)).unwrap();
        let turn_b = open_mark_turn(&mark_b_before);

        let small_b = exchange(B, "first ask", "half") + &exchange(B, "other ask", "other reply");
        assert!(small_b.len() < big_b.len());
        fs::write(seat.log(B), &small_b).unwrap();
        let ran = far.stop(B, ALL);
        assert!(ran.err.contains("has no open turn of its own"), "{ran:?}");
        assert_eq!(turn_by_id(&seat, &turn_b).0, "Incomplete");
        assert_eq!(
            fs::read_to_string(open_mark_path(&seat, B)).unwrap(),
            mark_b_before,
            "number beyond log length must leave open mark untouched"
        );
        assert!(seat.turn("other reply").2.contains("other ask"));
    }]);
}

/// Row 4 (c) & F4: a file of the far log's name planted in the hook's working folder and key
/// folder on the vault's machine is NEVER opened or read on start, cut reconciliation, fallback
/// reconciliation, dropped-start cut recording, or end.
#[test]
fn a_file_of_the_far_logs_name_in_the_hooks_folder_is_not_read() {
    at_one_vault(&[|vault, key| {
        let seat = vault.seat("far-planted", Some(key));
        let far = seat.far("claude-code");
        let vault_cwd = seat.home.join("vault-cwd");
        fs::create_dir_all(&vault_cwd).unwrap();

        // Run the vault-side hook process with `vault_cwd` as its working directory.
        let stand_in = format!(
            r#"#!/usr/bin/python3 -I
import os, subprocess, sys
event = sys.stdin.read()
with open(os.environ["HOME"] + "/crossed", "a+") as crossed:
    crossed.write(event.split("\n")[1] + "\n")
    crossed.seek(0)
    cut = len(crossed.readlines()) > int(os.environ["CALLS"])
line = ["sh", "-c", " ".join(sys.argv[sys.argv.index("vault-host") + 1:])]
far = {{"HOME": "/", "PATH": "/usr/bin:/bin", "SSH_CONNECTION": "10.0.0.7 5 10.0.0.1 22"}}
ran = subprocess.run(line, input=event[:len(event) // 2] if cut else event, env=far, cwd={:?}, text=True)
sys.exit(255 if cut else ran.returncode)
"#,
            vault_cwd.to_str().unwrap()
        );
        let ssh = seat.home.join("ssh");
        fs::write(&ssh, stand_in).unwrap();
        fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();

        // Plant `{A}.jsonl` in BOTH the vault hook's working folder and its key folder.
        let planted = exchange(A, "first ask", "PLANTED_VAULT_CANARY_ONE")
            + &exchange(A, "second ask", "PLANTED_VAULT_CANARY_TWO")
            + &exchange(A, "third ask", "PLANTED_VAULT_CANARY_THREE")
            + &exchange(A, "fourth ask", "PLANTED_VAULT_CANARY_FOUR");
        let far_name = format!("{A}.jsonl");
        fs::write(vault_cwd.join(&far_name), &planted).unwrap();
        fs::write(seat.folder.as_ref().unwrap().join(&far_name), &planted).unwrap();

        // 1. Far start with real far log absent: records 0 bytes (never stats planted file).
        let ran = far.start(A, "first ask");
        assert!(ran.err.is_empty(), "{ran:?}");
        let mark_1 = fs::read_to_string(open_mark_path(&seat, A)).unwrap();
        assert!(
            mark_1.lines().any(|l| l == format!("log far 0 {far_name}")),
            "{mark_1}"
        );
        let turn_1 = open_mark_turn(&mark_1);

        // 2. Cutting far start: `reconcile_prior_opening` with far transcript must not read planted file.
        let ran = far.start(A, "second ask");
        assert!(ran.err.is_empty(), "{ran:?}");
        let (_, text_1) = turn_by_id(&seat, &turn_1);
        assert!(
            !text_1.contains("PLANTED_VAULT_CANARY"),
            "cut turn 1 read planted file:\n{text_1}"
        );
        let turn_2 = open_mark_turn(&fs::read_to_string(open_mark_path(&seat, A)).unwrap());

        // 3. Unplaced start (no transcript) cutting turn 2 from `vault_cwd`: triggers fallback_log
        // path in `reconcile_prior_opening` on `old_mark.log = Some(Far)` -> must not read planted file.
        let no_place = frame_carried(&json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": A,
            "prompt": "third ask",
            "session_log": [],
        }));
        let words = seat.words("start");
        let mut cmd = Command::new(&words[0]);
        cmd.args(&words[1..])
            .current_dir(&vault_cwd)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", "/")
            .env("ONEIRON_DOOR", &seat.door.at)
            .env("SSH_CONNECTION", "10.0.0.7 5 10.0.0.1 22")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(no_place.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
        let (_, text_2) = turn_by_id(&seat, &turn_2);
        assert!(
            !text_2.contains("PLANTED_VAULT_CANARY"),
            "fallback reconcile read planted file:\n{text_2}"
        );

        // 4. Dropped-start far end (Rule A cut): records `cut ` WITHOUT `cut-log `, and reconciling
        // that cut on the next start never opens the planted file.
        let ran = far.start(A, "fourth ask");
        assert!(ran.err.is_empty(), "{ran:?}");
        let turn_4 = open_mark_turn(&fs::read_to_string(open_mark_path(&seat, A)).unwrap());
        let real_log = exchange(A, "fourth ask", "real fourth partial")
            + &exchange(A, "fifth ask", "real fifth reply");
        fs::write(seat.log(A), &real_log).unwrap();
        let ran = far.stop(A, ALL);
        assert!(ran.err.contains("has no open turn of its own"), "{ran:?}");
        let mark_cut = fs::read_to_string(open_mark_path(&seat, A)).unwrap();
        assert!(
            mark_cut.lines().any(|l| l.starts_with("cut ")),
            "dropped-start far end should record cut:\n{mark_cut}"
        );
        assert!(
            !mark_cut.lines().any(|l| l.starts_with("cut-log ")),
            "far cut must never write a cut-log disk path:\n{mark_cut}"
        );
        assert!(seat.turn("real fifth reply").2.contains("fifth ask"));

        let ran = far.start(A, "sixth ask");
        assert!(ran.err.is_empty(), "{ran:?}");
        let (_, text_4) = turn_by_id(&seat, &turn_4);
        assert!(
            !text_4.contains("PLANTED_VAULT_CANARY"),
            "cut reconcile read planted file:\n{text_4}"
        );
        let turn_6 = open_mark_turn(&fs::read_to_string(open_mark_path(&seat, A)).unwrap());
        let final_log = real_log + &exchange(A, "sixth ask", "real sixth reply");
        fs::write(seat.log(A), &final_log).unwrap();
        let ran = far.stop(A, ALL);
        assert!(ran.err.is_empty(), "{ran:?}");
        let (end_6, text_6) = turn_by_id(&seat, &turn_6);
        assert_eq!(end_6, "Complete", "{text_6}");
        assert!(text_6.contains("real sixth reply"), "{text_6}");

        for turn in seat.turns() {
            let whole: String = turn["messages"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|m| m["text"].as_str())
                .collect();
            assert!(
                !whole.contains("PLANTED_VAULT_CANARY"),
                "planted vault file leaked into room:\n{whole}"
            );
        }
    }]);
}

/// Row 4 (e) & F1: the framed start of a session with nothing open holds the log's byte length and
/// carried name beside the event's own fields, with `session_log: []`, no byte of the log, and no
/// folder of the far machine.
#[test]
fn a_framed_far_start_holds_the_logs_length_and_name_and_no_byte_of_it() {
    at_one_vault(&[|vault, key| {
        let install_raw_ssh = |seat: &Seat<'_>| {
            let stand_in = r#"#!/usr/bin/python3 -I
import json, os, subprocess, sys
event = sys.stdin.read()
with open(os.environ["HOME"] + "/crossed_raw", "a") as raw:
    raw.write(json.dumps([sys.argv, event]) + "\n")
with open(os.environ["HOME"] + "/crossed", "a+") as crossed:
    crossed.write(event.split("\n")[1] + "\n")
    crossed.seek(0)
    cut = len(crossed.readlines()) > int(os.environ["CALLS"])
line = ["sh", "-c", " ".join(sys.argv[sys.argv.index("vault-host") + 1:])]
far = {"HOME": "/", "PATH": "/usr/bin:/bin", "SSH_CONNECTION": "10.0.0.7 5 10.0.0.1 22"}
ran = subprocess.run(line, input=event[:len(event) // 2] if cut else event, env=far, text=True)
sys.exit(255 if cut else ran.returncode)
"#;
            let ssh = seat.home.join("ssh");
            fs::write(&ssh, stand_in).unwrap();
            fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();
        };

        let verify_frame = |raw: &str| -> Value {
            let mut child = Command::new("python3")
                .args([
                    "-I",
                    "-c",
                    r#"import hashlib, json, sys
frame = sys.stdin.read()
assert frame.startswith("[oneiron.carried/1 "), frame[:80]
assert frame.endswith("\n[/oneiron.carried/1]\n"), frame[-80:]
head, rest = frame[len("[oneiron.carried/1 "):].split("\n", 1)
assert head.endswith("]")
length_s, sha = head[:-1].split(" ")
body = rest[:-len("\n[/oneiron.carried/1]\n")]
assert len(body.encode()) == int(length_s), (len(body.encode()), length_s)
assert hashlib.sha256(body.encode()).hexdigest() == sha
print(body)"#,
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(raw.as_bytes())
                .unwrap();
            let done = child.wait_with_output().unwrap();
            assert!(done.status.success(), "{}", text(&done.stderr));
            serde_json::from_slice(&done.stdout).unwrap()
        };

        // 1. Unwritten log with nothing open: length 0, filename only, no folder.
        let seat1 = vault.seat("far-start-new", Some(key));
        let far1 = seat1.far("claude-code");
        install_raw_ssh(&seat1);
        assert!(seat1.turns().is_empty());
        let ran = far1.start(A, "weigh the flour");
        assert!(ran.err.is_empty(), "{ran:?}");
        let lines: Vec<String> = fs::read_to_string(seat1.home.join("crossed_raw"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(lines.len(), 1, "{lines:?}");
        let (argv, framed): (Vec<String>, String) = serde_json::from_str(&lines[0]).unwrap();
        let body = verify_frame(&framed);
        assert_eq!(
            body,
            json!({
                "hook_event_name": "UserPromptSubmit",
                "session_id": A,
                "prompt": "weigh the flour",
                "session_log": [],
                "session_log_name": format!("{A}.jsonl"),
                "session_log_bytes": 0,
            })
        );
        let home1 = seat1.home.display().to_string();
        assert!(!framed.contains(&home1), "far folder crossed: {framed}");
        assert!(!framed.contains("logs/"), "far folder crossed: {framed}");
        assert!(
            !argv.concat().contains("logs/") && !argv.concat().contains(A),
            "{argv:?}"
        );

        // 2. Existing log of a fresh session with nothing open: exact byte length and name,
        // zero bytes of the log, zero folders of the far machine.
        let seat2 = vault.seat("far-start-sized", Some(key));
        let far2 = seat2.far("claude-code");
        install_raw_ssh(&seat2);
        let secret = "SECRET_LOG_WORDS_NEVER_SENT_ON_START";
        let existing = exchange(B, "earlier secret ask", secret);
        fs::write(seat2.log(B), &existing).unwrap();
        let ran = far2.start(B, "sift the flour");
        assert!(ran.err.is_empty(), "{ran:?}");
        let lines: Vec<String> = fs::read_to_string(seat2.home.join("crossed_raw"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(lines.len(), 1, "{lines:?}");
        let (argv, framed): (Vec<String>, String) = serde_json::from_str(&lines[0]).unwrap();
        let body = verify_frame(&framed);
        assert_eq!(
            body,
            json!({
                "hook_event_name": "UserPromptSubmit",
                "session_id": B,
                "prompt": "sift the flour",
                "session_log": [],
                "session_log_name": format!("{B}.jsonl"),
                "session_log_bytes": existing.len(),
            })
        );
        let home2 = seat2.home.display().to_string();
        assert!(
            !framed.contains(secret),
            "log bytes crossed on start: {framed}"
        );
        assert!(
            !framed.contains("earlier secret ask"),
            "log bytes crossed on start: {framed}"
        );
        assert!(!framed.contains(&home2), "far folder crossed: {framed}");
        assert!(!framed.contains("logs/"), "far folder crossed: {framed}");
        assert!(
            !argv.concat().contains("logs/") && !argv.concat().contains(secret),
            "{argv:?}"
        );

        // 3. Antigravity-layout log with nothing open: name matches `logs(mark)` (4 trailing parts),
        // exact byte length, no parent folder and no byte of the log.
        let seat3 = vault.seat("far-start-agy", Some(key));
        let far3 = seat3.far("claude-code");
        install_raw_ssh(&seat3);
        let agy_dir = seat3.home.join("brain/conv-9/.system_generated/logs");
        fs::create_dir_all(&agy_dir).unwrap();
        let agy_log = agy_dir.join("transcript.jsonl");
        let agy_secret = "AGY_SECRET_NEVER_ON_START";
        let agy_body = json!({"type": "USER_INPUT", "content": agy_secret}).to_string() + "\n";
        fs::write(&agy_log, &agy_body).unwrap();
        let ran = far3.hook(
            "start",
            &json!({
                "hook_event_name": "UserPromptSubmit",
                "session_id": C,
                "prompt": "fold the dough",
                "transcript_path": agy_log,
            }),
            ALL,
        );
        assert!(ran.err.is_empty(), "{ran:?}");
        let lines: Vec<String> = fs::read_to_string(seat3.home.join("crossed_raw"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(lines.len(), 1, "{lines:?}");
        let (argv, framed): (Vec<String>, String) = serde_json::from_str(&lines[0]).unwrap();
        let body = verify_frame(&framed);
        assert_eq!(
            body,
            json!({
                "hook_event_name": "UserPromptSubmit",
                "session_id": C,
                "prompt": "fold the dough",
                "session_log": [],
                "session_log_name": "conv-9/.system_generated/logs/transcript.jsonl",
                "session_log_bytes": agy_body.len(),
            })
        );
        let home3 = seat3.home.display().to_string();
        assert!(!framed.contains(agy_secret), "{framed}");
        assert!(!framed.contains(&home3), "{framed}");
        assert!(!framed.contains("brain/"), "{framed}");
        assert!(
            !argv.concat().contains("brain/") && !argv.concat().contains(agy_secret),
            "{argv:?}"
        );
    }]);
}
