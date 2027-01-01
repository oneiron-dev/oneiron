//! Hooks run against a real vault. A proxy records `import.session` and simulates lost replies.
use crate::far::{ADAPTERS, Door, Import, Kept, ONEIRON, Service, frame, kit_mark_file};
use base64::{Engine, engine::general_purpose::STANDARD};
use core_pack_api::base::hex;
use host_node::hook::{
    AS_VAR, ENDED_WITHOUT_END_MARK, HARNESS_GONE_GRACE_SECONDS, NOT_KEPT_WHOLE, OPEN_TURNS,
    PLACE_VAR, ROOM_VAR, SESSION_LOGS, SESSION_VAR, TRANSCRIPT, TRANSCRIPT_UNREAD, UNREAD, WROTE,
};
use proofs_host::{
    kit::words,
    program::{Home, fed, program_is, read, script, with, world},
};
use serde_json::{Value, json};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const GONE: &str = "999999999/1";
const SHORT: Duration = Duration::from_secs(20);
const DEADLINE: &str = "board.start.deadline_ms";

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

#[derive(Debug)]
struct Ran {
    out: String,
    err: String,
    took: Duration,
}

impl Ran {
    #[track_caller]
    fn clean(self) -> String {
        assert!(self.err.is_empty(), "{self:?}");
        self.out
    }
}

struct Seat<'v> {
    vault: &'v Home,
    folder: Option<PathBuf>,
    place: Value,
    room: String,
    home: PathBuf,
    door: Door<Mutex<Service>>,
}

impl<'v> Seat<'v> {
    fn new(vault: &'v Home, name: &str, key: Option<&Path>) -> Self {
        let home = vault.file(name);
        fs::create_dir_all(home.join("logs")).unwrap();
        fs::write(home.join("machine-id"), "local-seat").unwrap();
        let folder = key.map(|key| {
            // Session marks live beside the signing key and must be private to this seat.
            let folder = home.join("key");
            let copy = Command::new("cp").arg("-a").args([key, &folder]).status();
            assert!(copy.unwrap().success());
            folder
        });
        let place = world();
        let room = vault.owner_at(&place, "scope.make_room", Value::Null);
        let service = Service::new(vault.first_person().clone());
        Self {
            vault,
            folder,
            place,
            room: room.as_str().unwrap().to_owned(),
            door: Door::open(home.join("door"), vault.door.clone(), Mutex::new(service)),
            home,
        }
    }

    fn words(&self, event: &str) -> Vec<String> {
        let mut words = vec![ONEIRON.to_string()];
        if let Some(folder) = &self.folder {
            words.extend(["--as".into(), folder.display().to_string()]);
        }
        let place = self.place.to_string();
        let args = ["hook", event, "--room", &self.room, "--place", &place];
        words.extend(args.map(String::from));
        words
    }

    fn run(&self, words: &[String], input: &str, env: &[(&str, &str)]) -> Ran {
        let since = Instant::now();
        let mut hook = Command::new(&words[0]);
        hook.args(&words[1..])
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", self.home.display()))
            .env("HOME", &self.home)
            .env("ONEIRON_DOOR", &self.door.at)
            .env("ONEIRON_MACHINE_ID_PATH", self.home.join("machine-id"))
            .envs(env.iter().copied());
        let output = fed(&mut hook, input.as_bytes());
        let ran = Ran {
            out: text(&output.stdout),
            err: text(&output.stderr),
            took: since.elapsed(),
        };
        assert!(
            output.status.success(),
            "a hook never blocks its harness: {ran:?}"
        );
        ran
    }

    fn hook(&self, event: &str, input: &Value) -> Ran {
        self.run(&self.words(event), &input.to_string(), &[])
    }

    fn event(&self, verb: &str, session: &str, log: Option<&Path>, mut event: Value) -> Ran {
        event["session_id"] = json!(session);
        if let Some(log) = log {
            event["transcript_path"] = json!(log);
        }
        self.hook(verb, &event)
    }

    fn start(&self, session: &str, log: Option<&Path>, asked: &str) -> Ran {
        let event = json!({"hook_event_name":"UserPromptSubmit","prompt":asked});
        self.event("start", session, log, event)
    }

    fn stop(&self, session: &str, log: Option<&Path>) -> Ran {
        let event =
            json!({"hook_event_name":"Stop","last_assistant_message":"the last words alone"});
        self.event("end", session, log, event)
    }

    fn stop_in_vain(&self, session: &str, log: &Path) -> Ran {
        self.vault.set(DEADLINE, json!({"Int": SHORT.as_millis()}));
        let ran = self.stop(session, Some(log));
        self.vault
            .set(DEADLINE, json!({"Int": Service::WAIT.as_millis()}));
        ran
    }

    fn log(&self, session: &str) -> PathBuf {
        self.home.join(format!("logs/{session}.jsonl"))
    }

    fn turns(&self) -> Vec<Value> {
        let args = json!({"room": self.room, "after": null, "rows": 200, "order": "OldestFirst"});
        let mut page = self.vault.owner_at(&self.place, "talk.read.room", args);
        serde_json::from_value(page["turns"].take()).unwrap()
    }

    fn turn(&self, needle: &str) -> (String, String, String) {
        let turns = self.turns();
        let mut matches = turns.iter().filter(|turn| words(turn).contains(needle));
        let turn = matches
            .next()
            .unwrap_or_else(|| panic!("{needle} not in {turns:#?}"));
        assert!(
            matches.next().is_none(),
            "{needle} appears twice: {turns:#?}"
        );
        (read(&turn["turn"]), read(&turn["end"]), words(turn))
    }

    fn open_mark(&self, session: &str) -> PathBuf {
        self.folder
            .as_ref()
            .unwrap()
            .join(OPEN_TURNS)
            .join(hex::encode(session.as_bytes()))
    }

    fn opening(&self, session: &str) -> String {
        fs::read_to_string(self.open_mark(session)).unwrap()
    }

    fn by_id(&self, id: &str) -> (String, String) {
        let turns = self.turns();
        let turn = turns
            .iter()
            .find(|t| t["turn"] == id)
            .unwrap_or_else(|| panic!("{id} not in {turns:#?}"));
        (read(&turn["end"]), words(turn))
    }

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
        let mut marks = self.marks().into_iter().map(|(_, mark)| mark);
        marks.find(|mark| mark["session"] == session)
    }

    // The dead harness has passed the grace period for adoption by another session.
    fn kill(&self, session: &str) {
        self.runs_in(session, GONE);
        let open = self.open_mark(session);
        if let Ok(mark) = fs::read_to_string(&open) {
            let began =
                std::time::SystemTime::now() - Duration::from_secs(HARNESS_GONE_GRACE_SECONDS + 5);
            let began = began.duration_since(std::time::UNIX_EPOCH).unwrap();
            let mut lines: Vec<String> = mark.lines().map(str::to_owned).collect();
            lines[1] = began.as_nanos().to_string();
            fs::write(open, lines.join("\n") + "\n").unwrap();
        }
    }

    fn runs_in(&self, session: &str, harness: &str) {
        let named = |marked: &str| -> String {
            let mut lines: Vec<_> = marked.lines().map(str::to_owned).collect();
            for line in &mut lines {
                if line.starts_with("harness ") {
                    *line = format!("harness {harness}");
                }
            }
            lines.join("\n") + "\n"
        };
        for (file, mut mark) in self.marks() {
            if mark["session"] == session {
                mark["runs"] = json!(named(mark["runs"].as_str().unwrap()));
                fs::write(file, mark.to_string()).unwrap();
            }
        }
        let open = self.open_mark(session);
        if let Ok(mark) = fs::read_to_string(&open) {
            fs::write(open, named(&mark)).unwrap();
        }
    }

    #[track_caller]
    fn imported(&self, session: &str, expected: impl AsRef<[u8]>) -> Kept {
        let kept = self.door.kept("claude-code", session);
        assert!(
            kept.bytes == expected.as_ref(),
            "{session}: bytes differ from log"
        );
        kept
    }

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

const CLAUDE: (&str, &str) = ("ONEIRON_HARNESS", "claude-code");
const FAR_PIECE: usize = 512 * 1024;
const ALL: usize = usize::MAX;

struct Far<'s> {
    seat: &'s Seat<'s>,
    words: Vec<String>,
}

// Simulate sshd with a clean remote environment. A dropped connection forwards half a frame.
const SSH: &str = r#"#!/usr/bin/python3 -I
import json, os, subprocess, sys
from pathlib import Path
home = Path.home()
event = sys.stdin.read()
with (home / "crossed").open("a+") as crossed:
    crossed.write(json.dumps([sys.argv, event]) + "\n")
    crossed.seek(0)
    cut = len(crossed.readlines()) > int(os.environ["CALLS"])
line = ["sh", "-c", " ".join(sys.argv[sys.argv.index("vault-host") + 1:])]
far = {"HOME": "/", "PATH": "/usr/bin:/bin", "SSH_CONNECTION": "10.0.0.7 5 10.0.0.1 22"}
ran = subprocess.run(line, input=event[:len(event) // 2] if cut else event, env=far,
                     cwd=home / "vault-cwd", text=True)
sys.exit(255 if cut else ran.returncode)
"#;

impl Seat<'_> {
    fn far(&self, binding: (&str, &str)) -> Far<'_> {
        fs::create_dir_all(self.home.join("vault-cwd")).unwrap();
        script(&self.home, "ssh", SSH);
        let [carries, ssh, _] = &*ADAPTERS;
        let run = ["python3", "-I", "-c"];
        let mut words = [
            &run[..],
            &[carries.as_str()],
            &run,
            &[ssh.as_str(), "vault-host"],
        ]
        .concat();
        let place = self.place.to_string();
        let bound = [
            ("ONEIRON_DOOR", self.door.at.to_str().unwrap()),
            (AS_VAR, self.folder.as_ref().unwrap().to_str().unwrap()),
            (PLACE_VAR, &place),
            (ROOM_VAR, &*self.room),
            binding,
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
    fn hook(&self, verb: &str, event: &Value, calls: usize) -> Ran {
        fs::write(self.seat.home.join("crossed"), "").unwrap();
        let words = [&self.words[..], &[verb.to_string()]].concat();
        let calls = calls.to_string();
        let env = [("CALLS", &*calls)];
        self.seat.run(&words, &event.to_string(), &env)
    }

    fn frames(&self) -> Vec<(Vec<String>, String)> {
        let file = fs::read_to_string(self.seat.home.join("crossed")).unwrap();
        file.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn crossed(&self) -> Vec<Value> {
        self.frames()
            .into_iter()
            .map(|(_, frame)| serde_json::from_str(frame.lines().nth(1).unwrap()).unwrap())
            .collect()
    }

    fn start(&self, session: &str, asked: &str) -> Ran {
        self.at(session, Some(asked), &self.seat.log(session), ALL)
    }

    fn stop(&self, session: &str, calls: usize) -> Ran {
        self.at(session, None, &self.seat.log(session), calls)
    }

    fn at(&self, session: &str, prompt: Option<&str>, path: &Path, calls: usize) -> Ran {
        let mut event = json!({"session_id": session, "transcript_path":path});
        let verb = if let Some(prompt) = prompt {
            event["hook_event_name"] = json!("UserPromptSubmit");
            event["prompt"] = json!(prompt);
            "start"
        } else {
            event["hook_event_name"] = json!("Stop");
            "end"
        };
        let ran = self.hook(verb, &event, calls);
        for (argv, frame) in self.frames() {
            let words = argv.concat();
            let local = self.seat.home.join(".claude");
            let local = local.to_str().unwrap();
            assert!(!words.contains(local) && !frame.contains(local));
            assert!(
                !words.contains("cheese") && !words.contains("barley"),
                "{words}"
            );
            assert!(frame.starts_with("[oneiron.carried/1 "));
        }
        ran
    }

    fn mark(&self, session: &str) -> Option<Value> {
        self.mark_file(session).map(|(_, mark)| mark)
    }

    fn mark_file(&self, session: &str) -> Option<(PathBuf, Value)> {
        let root = self
            .seat
            .home
            .join(".local/state/oneiron")
            .join(SESSION_LOGS);
        kit_mark_file(&root, session)
    }

    fn is_settled(&self, session: &str) {
        let vault = self.seat.mark(session).unwrap();
        let owes = [&vault["links"], &vault["unsure"], &vault["owed"]];
        assert_eq!(owes, [&json!([]), &Value::Null, &json!(false)], "{vault}");
        let kit = self.mark(session).unwrap();
        assert_eq!(kit["progress"], json!({}), "{kit}");
    }
}

fn long(session: &str) -> String {
    let filler = exchange(session, "fill the sacks", &"barley ".repeat(2_000));
    filler.repeat(FAR_PIECE / filler.len() + 1)
}

fn observation(title: &str, words: &str) -> Value {
    json!({"kind": "observation", "title": title, "text": words, "tags": [], "about": [],
        "source": "Observed", "written_from": [], "origin": null, "overrides": {}})
}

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

fn a_stop_hands_over_the_whole_session(vault: &Home, key: &Path) {
    for (name, key) in [("keyed", Some(key)), ("local", None)] {
        let seat = Seat::new(vault, name, key);
        let log = seat.log(A);
        let prior = exchange(A, "count the pears", "eight");
        let first = prior.clone() + &exchange(A, "and the apples", "nine");
        fs::write(&log, &prior).unwrap();
        let apples = observation("apples", "The apples lie in the north shed.");
        vault.owner_at(&seat.place, "notes.create", apples);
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
        assert_eq!(ran.out, format!("kept turn {turn} in room {}\n", seat.room));
        let (_, end, said) = seat.turn("and the apples");
        assert_eq!((seat.turns().len(), &*end), (1, "Complete"));
        assert!(said.contains("nine") && !said.contains("eight"), "{said}");
        assert_eq!((&sent[0].room, &sent[0].turn), (&None, &None));
        let last = sent.last().unwrap();
        assert_eq!(last.room.as_deref(), Some(&*seat.room));
        assert_eq!(last.turn.as_deref(), Some(&*turn));
        assert_eq!(last.actor.as_deref(), vault.first_person().as_str());
        assert_eq!(last.project, None, "the place is in no one project");

        let more = first + &exchange(A, "and the plums", "ten");
        seat.start(A, Some(&log), "and the plums");
        fs::write(&log, &more).unwrap();
        seat.stop(A, Some(&log));
        let grown = seat.imported(A, more);
        assert_eq!(grown.id, kept.id);
        assert_eq!(
            (grown.added[0], grown.added.iter().sum()),
            (10, 15),
            "{:?}",
            grown.added
        );
        let second = seat.both_ways(&grown, "and the plums");
        assert_eq!(grown.links.len(), 2, "links are added, none is replaced");
        assert_ne!(turn, second);
        for (_, mark) in seat.folder.iter().flat_map(|_| seat.marks()) {
            let mark = mark.to_string();
            assert!(!mark.contains("pears") && !mark.contains("nine"), "{mark}");
        }
    }
}

fn the_next_start_takes_up_a_killed_session(vault: &Home, key: &Path) {
    let seat = Seat::new(vault, "killed", Some(key));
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
    seat.start(C, Some(&seat.log(C)), "press the cider").clean();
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

    seat.kill(B);
    seat.start(C, Some(&seat.log(C)), "press the cider");
    seat.both_ways(&seat.door.kept("claude-code", B), "sweep the shed");
    seat.stop(C, None);
}

fn a_session_its_harness_left_is_taken_up(vault: &Home, key: &Path) {
    let seat = Seat::new(vault, "left", Some(key));
    let log = seat.log(A);
    seat.start(A, Some(&log), "bottle the honey");
    let part = exchange(A, "bottle the honey", "half of the jars");
    fs::write(&log, &part).unwrap();
    seat.start(B, Some(&seat.log(B)), "label the jars").clean();
    let (turn, end, _) = seat.turn("bottle the honey");
    if cfg!(target_os = "linux") {
        let kept = seat.imported(A, &part);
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
    let kept = seat.imported(A, &whole);
    assert!(kept.links.contains(&(seat.room.clone(), turn)));
    seat.both_ways(&kept, "bottle the rest");
    assert_eq!(kept.links.len(), 2);
}

fn a_session_goes_on_after_it_was_killed(vault: &Home, key: &Path) {
    let seat = Seat::new(vault, "resumed", Some(key));
    // Longer than the ids a mark's file is named after.
    let session = format!("seat-{}", "0123456789".repeat(10));
    let log = seat.home.join("logs/kept-by-another-name.jsonl");
    seat.start(&session, Some(&log), "prune the vines");
    let first = exchange(&session, "prune the vines", "row one");
    fs::write(&log, &first).unwrap();
    seat.kill(&session);
    seat.start(&session, Some(&log), "prune the rest");
    let kept = seat.imported(&session, &first);
    let cut = seat.turn("prune the vines").0;
    assert_eq!(kept.links, [(seat.room.clone(), cut)]);

    let part = first + &exchange(&session, "prune the rest", "all rows") + r#"{"type":"system","#;
    fs::write(&log, &part).unwrap();
    seat.stop(&session, None);
    let kept = seat.imported(&session, &part);
    seat.both_ways(&kept, "prune the rest");
    let late = part + "\"note\":1}\n" + &exchange(&session, "sharpen the shears", "sharp");
    fs::write(&log, &late).unwrap();
    seat.kill(&session);
    seat.start(B, None, "rest a while");
    let kept = seat.imported(&session, &late);
    assert_eq!(kept.links.len(), 2);
    assert!(seat.mark(&session).is_none());

    let long = format!("seat-{}", "0123456789".repeat(24));
    seat.stop(&long, Some(&log));
    seat.imported(&long, late);
}

fn an_older_vault_gets_the_log_on_its_upgrade(vault: &Home, key: &Path) {
    let seat = Seat::new(vault, "older", Some(key));
    seat.door.does(Import::Forward);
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
        &seat.place.to_string(),
    ];
    let words: Vec<String> = words.map(String::from).to_vec();
    let written = seat.run(
        &[words, vec![note.to_string()]].concat(),
        "",
        &[(SESSION_VAR, A)],
    );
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
    seat.start(B, None, "store the figs").clean();
    let kept = seat.imported(A, fs::read(&log).unwrap());
    assert_eq!(kept.links, [(seat.room.clone(), turn)]);
    assert_eq!(seat.mark(A).unwrap()["missed"], Value::Null);
    assert_eq!(
        seat.door.posts(),
        posts + 1,
        "the start tells its own opening alone"
    );
}

fn the_log_goes_whatever_the_room_shows(vault: &Home, key: &Path) {
    let seat = Seat::new(vault, "restricted", Some(key));
    let private = "sk-ant-api03-".to_string() + &"Zx9".repeat(31) + "AA";
    let log = seat.log(A);
    seat.start(A, Some(&log), "read the label");
    fs::write(&log, exchange(A, "read the label", &private)).unwrap();
    let ran = seat.stop(A, Some(&log));
    assert_eq!(ran.out, format!("{NOT_KEPT_WHOLE}\n"));
    let kept = seat.imported(A, fs::read(&log).unwrap());
    let (turn, end, whole) = seat.turn("read the label");
    assert_eq!((&kept.links[0].1, &*end), (&turn, "Incomplete"));
    assert!(!whole.contains(&private));

    let log = seat.log(B);
    fs::write(&log, b"not JSON\n\xff\xfe\n").unwrap();
    seat.start(B, Some(&log), "read the bark");
    let event = json!({"hook_event_name": "Stop", "session_id": B, "transcript_path": log});
    let ran = seat.hook("end", &event);
    assert!(ran.err.contains(TRANSCRIPT_UNREAD), "{ran:?}");
    let kept = seat.imported(B, b"not JSON\n\xff\xfe\n");
    assert_eq!(seat.turn("read the bark").1, "Incomplete");
    seat.both_ways(&kept, "read the bark");

    let log = seat.log(C);
    fs::write(&log, exchange(C, "read the wind", "west")).unwrap();
    seat.start(C, Some(&log), "read the wind");
    let words = ["python3", "-I", "-c", &ADAPTERS[2]]
        .map(String::from)
        .to_vec();
    let event = json!({"hook_event_name": "StopFailure", "session_id": C, "transcript_path": log,
        "error": "private to the seat", "last_assistant_message": "no reply"});
    seat.run(
        &[words, seat.words("end")].concat(),
        &event.to_string(),
        &[],
    );
    let kept = seat.imported(C, fs::read(&log).unwrap());
    seat.both_ways(&kept, "read the wind");
    let (_, end, whole) = seat.turn("read the wind");
    assert_eq!(end, "Incomplete");
    assert!(!whole.contains("private to") && !whole.contains("no reply"));

    let gone = "44444444-dddd-4ddd-8ddd-000000000004";
    let ran = seat.stop(gone, Some(&seat.log(gone)));
    assert!(
        ran.out.starts_with("kept turn ") && ran.err.contains("is not there"),
        "{ran:?}"
    );
}

fn helpers_are_children(vault: &Home, key: &Path) {
    let seat = Seat::new(vault, "helpers", Some(key));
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

fn at_one_vault(scenarios: &[fn(&Home, &Path)]) {
    program_is(ONEIRON);
    let vault = Home::of_its_own(&["notes", "talk"]);
    let key = vault.owner_key("key");
    vault.set(DEADLINE, json!({"Int": Service::WAIT.as_millis()}));
    for scenario in scenarios {
        scenario(&vault, &key.folder);
    }
}

#[test]
fn each_end_and_the_next_start_hand_the_session_over() {
    at_one_vault(&[
        a_stop_hands_over_the_whole_session,
        the_next_start_takes_up_a_killed_session,
        a_session_its_harness_left_is_taken_up,
        a_session_goes_on_after_it_was_killed,
        an_older_vault_gets_the_log_on_its_upgrade,
        the_log_goes_whatever_the_room_shows,
        helpers_are_children,
    ]);
}

fn a_silent_import_leaves_the_room_its_turn(vault: &Home, key: &Path) {
    let seat = Seat::new(vault, "silent", Some(key));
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

fn a_long_log_goes_on_piece_by_piece(vault: &Home, key: &Path) {
    let seat = Seat::new(vault, "long", Some(key));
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
    let kept = seat.imported(A, &whole);
    assert_eq!(kept.links, [(seat.room.clone(), turn)]);
    let sent = seat.door.sent();
    let version = &sent[0].snapshot;
    assert!(version.is_some() && sent.iter().all(|sent| sent.snapshot == *version));
    assert!(sent.iter().all(|sent| sent.total == Some(whole.len())));
    assert_eq!((sent[0].offset, sent[1].offset), (Some(0), Some(had)));
}

fn an_unheard_post_is_read_and_not_told_again(vault: &Home, key: &Path) {
    for (name, import, ask, said, next) in [
        (
            "unheard",
            Import::Taken,
            "call the ferry",
            "it comes",
            "look at the river",
        ),
        (
            "unheard-both",
            Import::Silent,
            "cross the ford",
            "crossed dry",
            "check the bank",
        ),
    ] {
        let seat = Seat::new(vault, name, Some(key));
        let log = seat.log(A);
        fs::write(&log, exchange(A, ask, said)).unwrap();
        seat.door.does(import);
        seat.door.withhold_post_reply(true);
        let ran = seat.stop_in_vain(A, &log);
        assert!(
            ran.out.is_empty() && ran.err.contains("not kept in time"),
            "{ran:?}"
        );
        let (turn, _, whole) = seat.turn(ask);
        if import == Import::Silent {
            assert!(!whole.contains(TRANSCRIPT), "{whole}");
            assert!(seat.door.nothing_kept());
        } else {
            assert!(seat.door.kept("claude-code", A).links.is_empty());
        }
        let posts = seat.door.posts();
        seat.door.does(Import::Taken);
        seat.door.withhold_post_reply(false);
        seat.start(B, None, next);
        let kept = seat.imported(A, fs::read(&log).unwrap());
        assert_eq!(kept.links, [(seat.room.clone(), turn)]);
        assert_eq!(seat.door.posts(), posts + 1, "only B's opening is posted");
        if import == Import::Taken {
            seat.both_ways(&kept, ask);
        } else {
            assert!(seat.mark(A).is_none_or(|mark| {
                mark["unsure"].is_null()
                    && mark["unsure_turns"].as_array().is_none_or(Vec::is_empty)
            }));
        }
    }
}

#[test]
fn a_door_that_does_not_answer_loses_neither() {
    at_one_vault(&[
        a_silent_import_leaves_the_room_its_turn,
        a_long_log_goes_on_piece_by_piece,
        an_unheard_post_is_read_and_not_told_again,
    ]);
}

fn antigravity_hands_its_whole_log_over(vault: &Home, key: &Path) {
    let seat = Seat::new(vault, "antigravity", Some(key));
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
        let input = json!({"conversationId": "brain-7", "rootConversationId": "brain-7",
            "transcriptPath": cut, "lastUserInput": "graft the pear"});
        let input = with(&input, more);
        let place = seat.place.to_string();
        let bound = [(ROOM_VAR, &*seat.room), (PLACE_VAR, &place)];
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

fn codex_hands_its_rollout_over(vault: &Home, key: &Path) {
    let seat = Seat::new(vault, "codex", Some(key));
    let day = seat.home.join("sessions/2026/12/22");
    fs::create_dir_all(&day).unwrap();
    let rollout = |id: &str, more: Value| {
        let log = day.join(format!("rollout-2026-12-22T10-00-00-{id}.jsonl"));
        let meta = with(&json!({"id": id}), more);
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

fn a_far_kit_sends_the_bytes(vault: &Home, key: &Path) {
    let seat = Seat::new(vault, "far", Some(key));
    let far = seat.far(("ONEIRON_MODEL", "a seat's model"));
    let folder = seat.home.join(".claude/projects/-far");
    fs::create_dir_all(folder.join(A).join("subagents")).unwrap();
    let log = folder.join(format!("{A}.jsonl"));
    let salt = observation("salt", "The salt stands by the door.");
    vault.owner_at(&seat.place, "notes.create", salt);
    let ran = far.at(A, Some("salt the cheese"), &log, ALL);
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
    let ran = far.at(A, None, &log, ALL);
    let kept = seat.imported(A, whole);
    let turn = seat.both_ways(&kept, "salt the cheese");
    assert_eq!(
        ran.clean(),
        format!("kept turn {turn} in room {}\n", seat.room)
    );
    assert_eq!(
        seat.door.kept("claude-code", "agent-9").parent.as_deref(),
        Some(A)
    );
    assert!(
        seat.turn("salt the cheese")
            .2
            .contains("salted on both sides")
    );

    let killed = folder.join(format!("{B}.jsonl"));
    far.at(B, Some("turn the cheese"), &killed, ALL);
    let part = exchange(B, "turn the cheese", "half turned");
    fs::write(&killed, &part).unwrap();
    let (file, mut mark) = far.mark_file(B).unwrap();
    assert!(!mark.to_string().contains("half turned"), "{mark}");
    mark["harness"] = json!([999_999_999, 1.0]);
    fs::write(file, mark.to_string()).unwrap();
    seat.door.does(Import::Refused);
    let log_c = folder.join(format!("{C}.jsonl"));
    far.at(C, Some("wash the cloth"), &log_c, ALL);
    assert!(far.mark(B).is_some(), "the vault does not have it yet");
    seat.door.does(Import::Taken);
    let ran = far.at(C, Some("hang the cloth up"), &log_c, ALL);
    assert!(
        ran.err.is_empty() && !ran.out.contains("session log kept"),
        "{ran:?}"
    );
    let kept = seat.imported(B, &part);
    let (turn, end, _) = seat.turn("turn the cheese");
    assert_eq!(kept.links, [(seat.room.clone(), turn)]);
    assert_eq!(end, "Incomplete", "a log that is handed over ends no turn");
    assert!(far.mark(B).is_none() && far.mark(C).is_some());

    // A session that its harness left inside a turn for another one goes as well.
    let left = exchange(C, "hang the cloth up", "it drips");
    fs::write(folder.join(format!("{C}.jsonl")), &left).unwrap();
    far.at(A, Some("cut the cheese"), &log, ALL);
    let kept = seat.imported(C, &left);
    let (turn, end, _) = seat.turn("hang the cloth up");
    assert!(kept.links.contains(&(seat.room.clone(), turn)));
    assert_eq!(end, "Incomplete");
    assert!(far.mark(C).is_none() && far.mark(A).is_some());
}

#[test]
fn every_kit_hands_its_own_harness_log_over() {
    at_one_vault(&[
        antigravity_hands_its_whole_log_over,
        codex_hands_its_rollout_over,
        a_far_kit_sends_the_bytes,
    ]);
}

#[test]
fn a_cut_far_hand_over_posts_nothing_in_the_room() {
    at_one_vault(&[|vault, key| {
        let seat = Seat::new(vault, "cut-far", Some(key));
        let private = "private-vault-secret sk-ant-api03-".to_string() + &"Zx9".repeat(31) + "AA";
        let secret_transcript = exchange(A, "keep this private", &private);
        let b64 = STANDARD.encode(secret_transcript);
        let event = |encoded: &str| {
            let log = json!({"name":format!("{A}.jsonl"), "base64":encoded});
            json!({"session_id":A, "session_log":[log]}).to_string()
        };
        let body = event(&b64);
        let framed = frame(&body);
        let b64_prefix = &b64[..32];
        let cut = |text: &str| text[..text.find(&b64).unwrap() + b64.len() / 2].to_string();
        let cut_unframed = cut(&body);
        let cut_framed = cut(&framed);
        let mut bad_sha = framed;
        let at = bad_sha.find("]\n").unwrap() - 1;
        let wrong = if bad_sha.as_bytes()[at] == b'0' {
            "1"
        } else {
            "0"
        };
        bad_sha.replace_range(at..at + 1, wrong);
        let bad_b64 = event("!!!not-valid-base64!!!");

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
            let turns = seat.turns();
            assert!(turns.is_empty(), "{label}: unexpected turns {turns:?}");
            assert_eq!(seat.door.posts(), 0, "{label}: posted to room");
            assert!(seat.door.sent().is_empty(), "{label}: imported cut bytes");
        }
    }]);
}

#[test]
fn a_long_far_log_makes_progress_across_starts() {
    at_one_vault(&[|vault, key| {
        let seat = Seat::new(vault, "long-far", Some(key));
        let far = seat.far(("ONEIRON_MODEL", "a seat's model"));

        let folder = seat.home.join(".claude/projects/-long-far");
        fs::create_dir_all(&folder).unwrap();
        let log_a = folder.join(format!("{A}.jsonl"));
        let log_b = folder.join(format!("{B}.jsonl"));
        let log_c = folder.join(format!("{C}.jsonl"));
        let prior = long(A).repeat(3);
        let whole = prior.clone()
            + &exchange(
                A,
                "weigh the heavy sacks",
                "all sixteen hundred kilos weighed",
            );
        fs::write(&log_a, &prior).unwrap();
        far.at(A, Some("weigh the heavy sacks"), &log_a, ALL)
            .clean();
        fs::write(&log_a, &whole).unwrap();

        // A two-call budget permits the turn and one piece. The next piece is interrupted.
        let mut snapshot = None;
        for (index, session, prompt, path) in [
            (0, A, None, &log_a),
            (1, B, Some("sweep the quay"), &log_b),
            (2, C, Some("lock the shed"), &log_c),
        ] {
            let last = session == C;
            let ran = far.at(session, prompt, path, if last { ALL } else { 2 });
            let (turn, end, text) = seat.turn("weigh the heavy sacks");
            assert_eq!(end, "Complete");
            assert!(text.contains("all sixteen hundred kilos weighed"));
            assert_eq!(seat.turns().len(), index + 1);
            match session {
                A => assert_eq!(ran.out, format!("kept turn {turn} in room {}\n", seat.room)),
                B => {
                    assert!(
                        ran.err
                            .contains("the carried event is incomplete or damaged: nothing kept"),
                        "{ran:?}"
                    );
                    assert!(!ran.err.contains("barley"));
                }
                _ => {
                    assert!(ran.err.is_empty(), "{ran:?}");
                    assert!(
                        !ran.out.contains("session log kept")
                            && !ran.out.contains("session log next")
                    );
                }
            }
            let sent = seat.door.sent();
            assert_eq!(sent.len(), if last { 2 } else { 1 });
            for (step, piece) in sent.iter().enumerate() {
                let start = (index + step) * FAR_PIECE;
                let stop = (start + FAR_PIECE).min(whole.len());
                assert_eq!(piece.offset, Some(start));
                assert_eq!(piece.total, Some(whole.len()));
                assert!(piece.bytes == whole.as_bytes()[start..stop]);
                let version = piece.snapshot.as_ref().unwrap();
                assert_eq!(snapshot.get_or_insert_with(|| version.clone()), version);
            }
            if last {
                assert!(far.mark(A).is_none());
                let kept = seat.imported(A, &whole);
                assert_eq!(kept.links, [(seat.room.clone(), turn)]);
            } else {
                let progress = far.mark(A).unwrap()["progress"].take();
                assert_eq!(
                    progress[format!("{A}.jsonl")]["offset"],
                    (index + 1) * FAR_PIECE
                );
            }
        }
    }]);
}

fn a_cut_far_log_is_bound_to_each_turn_it_owes(vault: &Home, key: &Path) {
    let seat = Seat::new(vault, "far-links", Some(key));
    let far = seat.far(CLAUDE);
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
    far.start(A, "thresh the barley").clean();
    let turn = |asked: &str| Some(seat.turn(asked).0);
    let turns = ["reap the barley", "thresh the barley", "sow the barley"].map(turn);
    assert_eq!(told(), turns.map(|turn| (Some(FAR_PIECE), turn)));
    seat.imported(A, whole);
    far.is_settled(A);

    far.start(A, "grind the barley");
    assert_eq!(told(), [(Some(0), turn("grind the barley"))]);
    far.is_settled(A);
    far.start(B, "bake the bread");
    assert!(far.mark(A).is_none(), "nothing of it is owed");
}

fn the_vaults_own_import_is_bound_to_each_turn(vault: &Home, key: &Path) {
    vault.install("import");
    let seat = Seat::new(vault, "far-own-import", Some(key));
    // The door passes the import on, and this vault links it.
    seat.door.does(Import::Forward);
    let mut far = seat.far(CLAUDE);
    // The kit's own text but for the size of its pieces: over half a megabyte this door takes seconds.
    let carries = far.words[3].replace("PIECE = 512 * 1024", "PIECE = 4 * 1024");
    assert_ne!(carries, far.words[3]);
    far.words[3] = carries;
    far.start(A, "load the cart");
    far.start(A, "tie it down");
    let two_pieces = exchange(A, "tie it down", &"tight ".repeat(1_000));
    fs::write(seat.log(A), two_pieces).unwrap();
    far.stop(A, ALL).clean();
    // The turn, and the two pieces once for each turn that is owed.
    assert_eq!(far.crossed().len(), 5);
    far.is_settled(A);
    let mark = seat.mark(A).unwrap();
    let read = json!({"session": mark["graph"], "after": null, "binding": null, "offset": null});
    let read = vault.owner_at(&seat.place, "talk.read.session", read);
    for asked in ["load the cart", "tie it down"] {
        let link = json!({"room": seat.room, "turn": seat.turn(asked).0});
        let links = read["links"].as_array().unwrap();
        assert!(links.contains(&link), "{asked}: {links:?}");
    }
}

#[test]
fn a_long_far_log_binds_multiple_owed_links_and_same_session_recovery() {
    at_one_vault(&[
        a_cut_far_log_is_bound_to_each_turn_it_owes,
        the_vaults_own_import_is_bound_to_each_turn,
    ]);
}

#[test]
fn a_long_log_only_codex_rollout_stays_chunked_and_posts_no_spurious_incomplete_turn() {
    at_one_vault(&[|vault, key| {
        let seat = Seat::new(vault, "far-codex", Some(key));
        let far = seat.far(("ONEIRON_HARNESS", "codex"));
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

#[test]
fn a_long_far_claude_log_with_non_utf8_posts_incomplete_turn_and_settles() {
    at_one_vault(&[|vault, key| {
        let seat = Seat::new(vault, "far-unread", Some(key));
        let far = seat.far(CLAUDE);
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
        assert!(!seat.open_mark(A).try_exists().unwrap());
        let kept = seat.imported(A, whole);
        assert_eq!(kept.links, [(seat.room.clone(), turn)]);
        far.is_settled(A);
    }]);
}

fn open_mark_turn(mark_text: &str) -> String {
    mark_text
        .lines()
        .find_map(|line| line.strip_prefix("turn "))
        .unwrap_or_else(|| panic!("no turn line in open mark:\n{mark_text}"))
        .to_owned()
}

fn frame_carried(body: &Value) -> String {
    frame(&body.to_string())
}

#[test]
fn a_far_end_with_the_whole_log_ties_by_place_and_leaves_an_older_row_of_equal_words() {
    at_one_vault(&[|vault, key| {
        let seat = Seat::new(vault, "far-place", Some(key));
        let far = seat.far(CLAUDE);
        let log = seat.log(A);
        let older = exchange(A, "check the gauge", "older gauge reading");
        fs::write(&log, &older).unwrap();

        far.start(A, "check the gauge").clean();

        let mark = seat.opening(A);
        let start = format!("log far {} {A}.jsonl", older.len());
        assert!(mark.lines().any(|line| line == start), "{mark}");
        let turn = open_mark_turn(&mark);

        let late = far.stop(A, ALL);
        assert!(late.err.contains("has no open turn of its own"), "{late:?}");
        let (end, body) = seat.by_id(&turn);
        assert_eq!(end, "Incomplete", "{body}");
        assert!(!body.contains("older gauge reading"), "{body}");
        assert_eq!(seat.opening(A), mark);
        assert_ne!(seat.turn("older gauge reading").0, turn);

        let mut log_text = older + &exchange(A, "check the gauge", "first fresh reading");
        fs::write(&log, &log_text).unwrap();
        let resume = json!({"hook_event_name":"SessionStart","source":"resume","session_id":A,"transcript_path":log});
        far.hook("start", &resume, ALL).clean();
        let mark = seat.opening(A);
        let next = format!("went on log far {} {A}.jsonl", log_text.len());
        assert!(mark.lines().any(|line| line == next), "{mark}");

        log_text.push_str(&exchange(A, "go on", "second fresh reading"));
        fs::write(&log, &log_text).unwrap();
        far.stop(A, ALL).clean();
        let (end, body) = seat.by_id(&turn);
        assert_eq!(end, "Complete", "{body}");
        for words in ["first fresh reading", "second fresh reading"] {
            assert!(body.contains(words), "{body}");
        }
        assert!(!body.contains("older gauge reading"), "{body}");
        assert!(!seat.open_mark(A).exists());
        let kept = seat.imported(A, &log_text);
        assert!(kept.links.contains(&(seat.room.clone(), turn)));
        far.is_settled(A);
    }]);
}

enum UnknownPosition {
    Unnumbered,
    Renamed,
    Truncated,
}

fn ends_without_position(seat: &Seat<'_>, reason: UnknownPosition) {
    use UnknownPosition::*;
    let far = seat.far(CLAUDE);
    for (session, prompt, first, dir) in [
        (A, "check the gauge", "older gauge reading", "conv-4"),
        (B, "first ask", "half", "conv-5"),
    ] {
        let same_ask = session == A;
        let initial = exchange(session, prompt, first);
        let mut carried = initial.clone();
        if !same_ask {
            carried.push_str(&exchange(session, "other ask", "other reply"));
        }
        let file = seat.open_mark(session);
        let mark = || fs::read_to_string(&file).unwrap();
        let (before, ran, expected) = match reason {
            // session_event.py at c0e55f3648 omitted the log coordinates.
            Unnumbered => {
                if same_ask {
                    fs::write(seat.log(session), &initial).unwrap();
                }
                let frame = frame_carried(&json!({
                    "hook_event_name": "UserPromptSubmit", "session_id": session,
                    "prompt": prompt, "session_log": [],
                }));
                let env = [("SSH_CONNECTION", "10.0.0.7 5 10.0.0.1 22")];
                seat.run(&seat.words("start"), &frame, &env).clean();
                let old = mark();
                assert!(!old.lines().any(|l| l.starts_with("log ")), "{old}");
                if !same_ask {
                    fs::write(seat.log(session), carried).unwrap();
                }
                (old, far.stop(session, ALL), first)
            }
            Renamed => {
                let name = format!("{dir}/.system_generated/logs");
                let logs = seat.home.join("brain").join(&name);
                fs::create_dir_all(&logs).unwrap();
                let path = logs.join("transcript.jsonl");
                fs::write(&path, &initial).unwrap();
                let start = json!({
                    "hook_event_name": "UserPromptSubmit", "session_id": session,
                    "prompt": prompt, "transcript_path": path,
                });
                far.hook("start", &start, ALL).clean();
                let event = &far.crossed()[0];
                let filename = format!("{name}/transcript.jsonl");
                assert_eq!(event["session_log_name"], filename);
                assert_eq!(event["session_log_bytes"], initial.len());
                let old = mark();
                let at = format!("log far {} {filename}", initial.len());
                assert!(old.lines().any(|l| l == at), "{old}");
                fs::write(logs.join("transcript_full.jsonl"), carried).unwrap();
                let end = json!({"hook_event_name": "Stop", "session_id": session, "transcript_path": path});
                let ran = far.hook("end", &end, ALL);
                assert_eq!(
                    far.crossed()[0]["session_log"][0]["name"],
                    format!("{name}/transcript_full.jsonl")
                );
                (old, ran, first)
            }
            Truncated => {
                let mut big = exchange(
                    session,
                    "earlier",
                    &"padding ".repeat(if same_ask { 80 } else { 120 }),
                );
                if same_ask {
                    big.push_str(&exchange(A, prompt, "old"));
                    carried = exchange(A, prompt, "shorter log reply");
                }
                fs::write(seat.log(session), &big).unwrap();
                far.start(session, prompt).clean();
                let old = mark();
                let at = format!("log far {} {session}.jsonl", big.len());
                assert!(old.lines().any(|l| l == at), "{old}");
                assert!(carried.len() < big.len());
                fs::write(seat.log(session), carried).unwrap();
                (old, far.stop(session, ALL), "shorter log reply")
            }
        };
        let turn = open_mark_turn(&before);
        let (state, text) = seat.by_id(&turn);
        if same_ask {
            assert!(ran.err.is_empty(), "{ran:?}");
            assert_eq!(state, "Complete", "{text}");
            assert!(text.contains(expected), "{text}");
            assert!(!file.try_exists().unwrap());
        } else {
            assert!(ran.err.contains("has no open turn of its own"), "{ran:?}");
            assert_eq!(state, "Incomplete");
            assert_eq!(mark(), before);
            assert!(seat.turn("other reply").2.contains("other ask"));
        }
    }
}

#[test]
fn a_far_start_without_usable_log_coordinates_still_requires_the_same_ask() {
    at_one_vault(&[|vault, key| {
        for (name, reason) in [
            ("far-other-name", UnknownPosition::Renamed),
            ("far-beyond", UnknownPosition::Truncated),
        ] {
            ends_without_position(&Seat::new(vault, name, Some(key)), reason);
        }
        let seat = Seat::new(vault, "far-no-num", Some(key));
        ends_without_position(&seat, UnknownPosition::Unnumbered);

        let far = seat.far(CLAUDE);
        let path = seat.log(C);
        fs::create_dir(&path).unwrap();
        far.start(C, "measure the cask").clean();
        let crossed = far.crossed();
        assert_eq!(crossed.len(), 1, "{crossed:?}");
        assert_eq!(crossed[0]["session_log"], json!([]));
        assert!(crossed[0].get("session_log_bytes").is_none(), "{crossed:?}");
        let mark = seat.opening(C);
        assert!(!mark.lines().any(|l| l.starts_with("log ")), "{mark}");
        let turn = open_mark_turn(&mark);
        fs::remove_dir(&path).unwrap();
        fs::write(&path, exchange(C, "measure the cask", "sixteen liters")).unwrap();
        far.stop(C, ALL).clean();
        let (state, text) = seat.by_id(&turn);
        assert_eq!(state, "Complete", "{text}");
        assert!(text.contains("sixteen liters"), "{text}");
    }]);
}

#[test]
fn a_file_of_the_far_logs_name_in_the_hooks_folder_is_not_read() {
    at_one_vault(&[|vault, key| {
        let seat = Seat::new(vault, "far-planted", Some(key));
        let far = seat.far(CLAUDE);
        let vault_cwd = seat.home.join("vault-cwd");

        let planted: String = ["first", "second", "third", "fourth"]
            .into_iter()
            .map(|n| {
                let answer = format!("PLANTED_VAULT_CANARY_{n}");
                exchange(A, &format!("{n} ask"), &answer)
            })
            .collect();
        let far_name = format!("{A}.jsonl");
        for folder in [&vault_cwd, seat.folder.as_ref().unwrap()] {
            fs::write(folder.join(&far_name), &planted).unwrap();
        }

        let start = |ask: &str| {
            far.start(A, ask).clean();
            open_mark_turn(&seat.opening(A))
        };
        let private = |text: &str| assert!(!text.contains("PLANTED_VAULT_CANARY"), "{text}");
        let first = start("first ask");
        let mark = seat.opening(A);
        let absent = format!("log far 0 {far_name}");
        assert!(mark.lines().any(|line| line == absent), "{mark}");

        let second = start("second ask");
        private(&seat.by_id(&first).1);

        // The unplaced start exercises the fallback with the matching filename in its cwd.
        let no_place = frame_carried(&json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": A,
            "prompt": "third ask",
            "session_log": [],
        }));
        let args = seat.words("start");
        let mut cmd = Command::new(&args[0]);
        cmd.args(&args[1..])
            .current_dir(&vault_cwd)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", "/")
            .env("ONEIRON_DOOR", &seat.door.at)
            .env("SSH_CONNECTION", "10.0.0.7 5 10.0.0.1 22");
        let out = fed(&mut cmd, no_place.as_bytes());
        assert!(out.status.success(), "{}", text(&out.stderr));

        private(&seat.by_id(&second).1);
        let fourth = start("fourth ask");
        let real_log = exchange(A, "fourth ask", "real fourth partial")
            + &exchange(A, "fifth ask", "real fifth reply");
        fs::write(seat.log(A), &real_log).unwrap();
        let ran = far.stop(A, ALL);
        assert!(ran.err.contains("has no open turn of its own"), "{ran:?}");

        let cut = seat.opening(A);
        assert!(cut.lines().any(|l| l.starts_with("cut ")), "{cut}");
        assert!(!cut.lines().any(|l| l.starts_with("cut-log ")), "{cut}");
        assert!(seat.turn("real fifth reply").2.contains("fifth ask"));

        let sixth = start("sixth ask");
        private(&seat.by_id(&fourth).1);
        let final_log = real_log + &exchange(A, "sixth ask", "real sixth reply");
        fs::write(seat.log(A), &final_log).unwrap();

        far.stop(A, ALL).clean();
        let (end, body) = seat.by_id(&sixth);
        assert_eq!(end, "Complete", "{body}");
        assert!(body.contains("real sixth reply"), "{body}");
        for turn in seat.turns() {
            private(&words(&turn));
        }
    }]);
}

#[test]
fn a_framed_far_start_holds_the_logs_length_and_name_and_no_byte_of_it() {
    at_one_vault(&[|vault, key| {
        let secret = "SECRET_LOG_WORDS_NEVER_SENT_ON_START";
        let agy = json!({"type":"USER_INPUT","content":secret}).to_string() + "\n";
        let existing = exchange(B, "earlier secret ask", secret);
        for (scenario, session, prompt, prior) in [
            ("new", A, "weigh the flour", ""),
            ("sized", B, "sift the flour", existing.as_str()),
            ("agy", C, "fold the dough", agy.as_str()),
        ] {
            let seat = Seat::new(vault, scenario, Some(key));
            let far = seat.far(CLAUDE);
            let (folder, name) = if session == C {
                (
                    "brain/",
                    "conv-9/.system_generated/logs/transcript.jsonl".to_owned(),
                )
            } else {
                ("logs/", format!("{session}.jsonl"))
            };
            let path = seat.home.join(folder).join(&name);
            if !prior.is_empty() {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, prior).unwrap();
            }
            assert!(seat.turns().is_empty());
            far.at(session, Some(prompt), &path, ALL).clean();
            let frames = far.frames();
            let [(argv, raw)] = frames.as_slice() else {
                panic!("expected one start frame: {frames:?}")
            };
            let body = raw.lines().nth(1).unwrap();
            assert_eq!(*raw, frame(body));
            assert_eq!(
                serde_json::from_str::<Value>(body).unwrap(),
                json!({
                    "hook_event_name":"UserPromptSubmit", "session_id":session, "prompt":prompt,
                    "session_log":[], "session_log_name":name, "session_log_bytes":prior.len(),
                })
            );
            let args = argv.concat();
            for private in [secret, "earlier secret ask", folder] {
                assert!(
                    !raw.contains(private) && !args.contains(private),
                    "{private} crossed"
                );
            }
            assert!(!raw.contains(seat.home.to_str().unwrap()));
            assert!(!args.contains(session));
        }
    }]);
}
