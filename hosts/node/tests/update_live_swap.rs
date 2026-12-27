//! `<program> host update --now` while an engine serves on listeners the trusted host keeps: each engine is a program of
//! its own with the real `run` entry point.

use core_pack_api::base::register::Name;
use core_pack_api::{BodyForm, Declaration, Version};
use host_node::door::{self, SILENT_AFTER, inherited};
use host_node::program::{self, Linked};
use proofs_host::program as lab;
use serde_json::{Value, json};
use std::fs::{self, Permissions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");
const WAIT: Duration = Duration::from_secs(30);

fn until(note: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < WAIT, "timed out: {note}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// An engine that is told apart by the one pack it links.
fn linked() -> Linked {
    let mut marker = Declaration::new(Name::new("engine_a"), Version::new(1, 0, 0));
    marker.body = BodyForm::Compiled;
    Linked::default().declaration(marker)
}

/// Invoked by the two installed launchers, using exactly the command's arguments.
#[test]
fn update_engine() {
    let Ok(role) = std::env::var("ENGINE") else {
        return;
    };
    if role != "a" {
        fs::write("starting", std::process::id().to_string()).unwrap();
        until("the waiting call is written", || Path::new("go").exists());
        std::process::exit(4);
    }
    let args = std::env::var("RUN_WORDS").unwrap();
    let words: Vec<_> = args.lines().collect();
    assert_eq!(
        program::main_on("engine", linked, |_| {}, &words),
        ExitCode::SUCCESS
    );
    fs::write(format!("closed-{}", std::process::id()), "").unwrap();
}

fn release(role: &str) -> String {
    let test = concat!(module_path!(), "::update_engine");
    let test = test.split_once("::").unwrap().1;
    format!(
        r#"#!/bin/sh
export ENGINE={role}
export RUN_WORDS="$(printf '%s\n' "$@")"
exec "$TEST_ENGINE" --exact {test} --nocapture
"#
    )
}

fn ask(path: &Path, method: &str, params: Value) -> Value {
    let answer = door::ask_waiting(path, method, &params, SILENT_AFTER).unwrap();
    assert!(answer.get("result").is_some(), "{answer}");
    answer["result"].clone()
}

fn line_from(stream: &UnixStream) -> String {
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    line
}

/// `line` as it stands, told at the door `path`, and the line it was answered.
fn told(path: &Path, line: &str) -> String {
    let mut stream = UnixStream::connect(path).unwrap();
    stream.write_all(line.as_bytes()).unwrap();
    line_from(&stream)
}

fn finish(mut child: Child) -> Output {
    until("process exit", || child.try_wait().unwrap().is_some());
    child.wait_with_output().unwrap()
}

struct Home {
    root: tempfile::TempDir,
    owner: PathBuf,
    seats: PathBuf,
    listeners: Vec<UnixListener>,
    a: Option<Child>,
}

impl Home {
    fn start(role: &str) -> Self {
        let root = tempfile::tempdir_in("/tmp").unwrap();
        let path = root.path();
        let (keys, data) = (path.join("keys"), path.join("data"));
        let made = Command::new(NODE)
            .arg("make")
            .arg(&data)
            .arg(&keys)
            .args(["--first-person", "Ann", "--recovery-kit"])
            .arg(path.join("kit"))
            .env("HOME", path)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let owner = door::door_in(&keys);
        let seats = path.join("seats");
        let listeners = [&seats, &owner]
            .map(|at| {
                let listener = UnixListener::bind(at).unwrap();
                fs::set_permissions(at, Permissions::from_mode(0o600)).unwrap();
                listener
            })
            .into();
        let bin = path.join(".oneiron/bin");
        let waiting = path.join(".oneiron/update-waiting");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&waiting).unwrap();
        // Only the child opens A for writing, so no other test's fork can inherit a writer.
        let install = "cat > oneiron.new && chmod 755 oneiron.new && mv oneiron.new oneiron";
        lab::said(lab::fed(
            Command::new("sh").current_dir(&bin).args(["-c", install]),
            release("a").as_bytes(),
        ));
        fs::write(waiting.join("oneiron"), release(role)).unwrap();
        fs::write(waiting.join("version.json"), r#"{"version":"2"}"#).unwrap();
        let mut home = Self {
            root,
            owner,
            seats,
            listeners,
            a: None,
        };
        let mut engine = home.command(&bin.join("oneiron"));
        engine
            .current_dir(home.root.path())
            .arg("run")
            .arg(&data)
            .arg(&keys)
            .arg("--seats")
            .arg(&home.seats)
            .args(["--code-fence", "none"])
            .stdout(Stdio::null());
        let a = inherited::spawn(engine, &home.listeners).unwrap();
        home.a = Some(a);
        // On a busy machine it may open its vault for longer than a caller waits in silence.
        door::ask_waiting(&home.owner, "linked", &json!({}), WAIT).unwrap();
        home.answered_by("engine_a");
        home
    }

    fn command(&self, program: &Path) -> Command {
        let mut cmd = Command::new(program);
        cmd.env("TEST_ENGINE", std::env::current_exe().unwrap())
            .env("HOME", self.root.path())
            .env(door::DOOR_VAR, &self.owner);
        cmd
    }

    /// `host update --now` by a program that holds the listeners from the `from`th on.
    fn press(&self, from: usize) -> Child {
        let mut cmd = self.command(Path::new(NODE));
        cmd.args(["host", "update", "--now"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        inherited::spawn(cmd, &self.listeners[from..]).unwrap()
    }

    /// A press that does not hear A's answer to its `stop`. The test stands at the Owner's path in front of A and carries
    /// each line and its answer, until the press tells A to stop. Then A's own socket is at the path again, and `astray`
    /// gets that line. What it gives is all the press hears.
    fn press_misled(&mut self, astray: impl FnOnce(&mut Self, &str) -> &'static str) -> Child {
        let aside = self.at("keys/door-aside");
        fs::rename(&self.owner, &aside).unwrap();
        let before = UnixListener::bind(&self.owner).unwrap();
        before.set_nonblocking(true).unwrap();
        fs::set_permissions(&self.owner, Permissions::from_mode(0o600)).unwrap();
        let press = self.press(0);
        loop {
            let mut came = None;
            until("the press tells its next line", || {
                came = before.accept().ok();
                came.is_some()
            });
            let (mut from_press, _) = came.unwrap();
            from_press.set_nonblocking(false).unwrap();
            let line = line_from(&from_press);
            if line.contains(r#""method":"stop""#) {
                fs::rename(&aside, &self.owner).unwrap();
                let heard = astray(self, &line);
                from_press.write_all(heard.as_bytes()).unwrap();
                return press;
            }
            let answer = told(&aside, &line);
            from_press.write_all(answer.as_bytes()).unwrap();
        }
    }

    fn answered_by(&self, name: &str) {
        for path in [&self.owner, &self.seats] {
            let linked = ask(path, "linked", json!({}));
            assert_eq!(linked["packs"][0]["name"], name);
        }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn drained(&mut self) {
        let ended = finish(self.a.take().unwrap());
        assert!(ended.status.success(), "{ended:?}");
        until("B has started but is not serving yet", || {
            self.at("starting").exists()
        });
    }

    // At this point A has exited and B is held before opening the vault. No retry:
    // the very same connection must carry the answer within the door's silence bound.
    fn between(&self, expected: &str) {
        let start = Instant::now();
        let mut stream = UnixStream::connect(&self.owner).unwrap();
        stream.set_read_timeout(Some(SILENT_AFTER)).unwrap();
        stream.set_write_timeout(Some(SILENT_AFTER)).unwrap();
        writeln!(
            stream,
            "{}",
            json!({"jsonrpc":"2.0", "id":1, "method":"linked", "params":{}})
        )
        .unwrap();
        fs::write(self.at("go"), "").unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        assert!(start.elapsed() < SILENT_AFTER);
        let answer: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(answer["result"]["packs"][0]["name"], expected);
    }

    fn stop(&self) {
        let pid = ask(&self.owner, "started_as", json!({}))["pid"]
            .as_u64()
            .unwrap();
        assert_eq!(ask(&self.owner, "stop", json!({}))["stopping"], true);
        until("last engine closed", || {
            self.at(&format!("closed-{pid}")).exists()
        });
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if let Some(child) = &mut self.a {
            let _ = child.kill();
            let _ = child.wait();
        }
        // On a test failure, don't leave a successor serving in its temporary home.
        let _ = door::ask_waiting(&self.owner, "stop", &json!({}), Duration::from_millis(200));
    }
}

/// A press whose program holds one of the two listeners changes nothing; one whose release ends before it serves puts the
/// engine before it back, and a call that came between them is answered on its own connection.
#[test]
fn update_exit_before_serving_restores_a() {
    let mut home = Home::start("exit");
    let press = finish(home.press(1));
    let error = String::from_utf8(press.stderr).unwrap();
    assert!(
        !press.status.success() && error.contains("has no listener"),
        "{error}"
    );
    assert!(home.a.as_mut().unwrap().try_wait().unwrap().is_none());
    home.answered_by("engine_a");

    let installed = home.at(".oneiron/bin/oneiron");
    let inode = fs::metadata(&installed).unwrap().ino();
    let press = home.press(0);
    home.drained();
    home.between("engine_a");
    let pressed = finish(press);
    let error = String::from_utf8(pressed.stderr).unwrap();
    for why in ["exit status: 4", "previous engine was restored"] {
        assert!(!pressed.status.success() && error.contains(why), "{error}");
    }
    assert_eq!(fs::metadata(installed).unwrap().ino(), inode);
    assert!(home.at(".oneiron/update-waiting/oneiron").exists());
    home.answered_by("engine_a");
    home.stop();
}

/// A is gone though its stop failed: the press starts it again on the listeners kept meanwhile, where it answers the
/// call that waits there and serves on. The press says so, after what failed: `why`.
fn restarted(home: &Home, press: Child, why: &str) {
    home.between("engine_a");
    let pressed = finish(press);
    let error = String::from_utf8(pressed.stderr).unwrap();
    for why in [why, "previous engine was restored"] {
        assert!(!pressed.status.success() && error.contains(why), "{error}");
    }
    assert!(home.at(".oneiron/update-waiting/oneiron").exists());
    home.answered_by("engine_a");
    home.stop();
}

/// A stops as it is told, and in place of its answer the press hears `heard`.
fn stopped_unheard(heard: &'static str, why: &str) {
    let mut home = Home::start("exit");
    let press = home.press_misled(|home, stop| {
        let answer = told(&home.owner, stop);
        assert!(answer.contains(r#""stopping":true"#), "{answer}");
        heard
    });
    assert!(finish(home.a.take().unwrap()).status.success());
    restarted(&home, press, why);
}

#[test]
fn update_a_lost_answer_to_the_stop_restarts_a() {
    stopped_unheard("", "the door's answer is no JSON");
}

/// An engine that cannot write the commits it holds back refuses the stop, and ends all the same.
#[test]
fn update_a_refused_stop_restarts_a() {
    let refusal = r#"{"id":1,"error":{"code":1,"message":"refused (store.stopped)"}}"#;
    stopped_unheard(refusal, "the durable stop failed");
}

/// A dies before it takes the stop, whose line stays in the kept listener's queue. The engine started again takes it
/// from there, and does not stop for it.
#[test]
fn update_a_stop_left_in_the_queue_does_not_stop_the_restarted_a() {
    let mut home = Home::start("exit");
    let press = home.press_misled(|home, stop| {
        let mut a = home.a.take().unwrap();
        a.kill().unwrap();
        a.wait().unwrap();
        let mut queued = UnixStream::connect(&home.owner).unwrap();
        queued.write_all(stop.as_bytes()).unwrap();
        ""
    });
    restarted(&home, press, "the door's answer is no JSON");
}

/// The stop never reaches A, which serves on: the press finds its locks held, starts no second engine beside it, and
/// does not say that it restored one.
#[test]
fn update_a_stop_a_never_heard_starts_no_second_engine() {
    let mut home = Home::start("exit");
    let pressed = finish(home.press_misled(|_, _| ""));
    let error = String::from_utf8(pressed.stderr).unwrap();
    for why in ["could not serve", "still holds"] {
        assert!(!pressed.status.success() && error.contains(why), "{error}");
    }
    assert!(!error.contains("previous engine was restored"), "{error}");
    let serving = ask(&home.owner, "started_as", json!({}));
    assert_eq!(serving["pid"], home.a.as_ref().unwrap().id());
    home.stop();
}

/// A caller asked A for its challenge, and tells the call it proved once A is gone: the engine that serves next takes
/// the proof.
#[test]
fn update_a_call_proved_to_a_is_answered_by_the_restored_a() {
    let mut home = Home::start("exit");
    let key = door::OwnKey::of_kit(&home.at("kit")).unwrap();
    let mut proofs = door::fresh_proofs_as(&home.seats, &key, 1).unwrap();
    let (name, proof) = proofs.remove(0);
    let press = home.press(0);
    home.drained();
    let read = json!({"verb":"people.read", "args":null, "call":name, "as":proof});
    thread::scope(|scope| {
        let waiting = scope.spawn(|| ask(&home.seats, "call", read));
        home.between("engine_a");
        let read = waiting.join().unwrap();
        assert_eq!(read["answer"], "done", "{read}");
    });
    assert!(!finish(press).status.success());
    home.stop();
}

/// A challenge nobody told the call for holds no stop up once its window ended, however long `machine.door_stop_wait_ms`
/// lets a started engine wait for a proof. That engine refuses such a proof, and so does the next.
#[test]
fn update_swap_expired_challenge_never_holds_started_door_stop_open() {
    const STOP_WAIT: &str = "machine.door_stop_wait_ms";
    lab::program_is(NODE);
    let mut home = lab::Home::supplied();
    let lead = home.seat("lead");
    home.member(&lead);
    let key = lead.key();
    // Three challenges as the next engine finds them: made this many minutes ago, each with its caller's proof over that
    // moment. A challenge waits ten minutes, so the first is still good: it shows that the engine read what was left to
    // it, and that the other two are refused for their age alone.
    let mut left = Vec::new();
    let [in_time, told_late, never_told] = [5, 11, 11].map(|minutes| {
        let call = door::fresh_name();
        let mut asked = ask(&home.seats, "challenge", json!({"call": call}));
        let at = asked["challenge"]["at"].as_u64().unwrap() - minutes * 60 * 1000;
        asked["challenge"]["at"] = json!(at);
        left.push(json!([asked["call"], at, at]));
        let proof = key.prove(&asked["challenge"]).unwrap();
        json!({
            "verb": "setting.read", "args": STOP_WAIT, "place": home.place,
            "call": call, "as": proof,
        })
    });
    home.stop();
    let waiting = home.machine.keys().join("challenges-waiting");
    fs::write(waiting, json!(left).to_string()).unwrap();
    let seats = home.seats.clone();
    let told = |call: &Value| door::ask_waiting(&seats, "call", call, WAIT).unwrap();

    home.open_supplied();
    let started_as = home.ask("started_as", json!({}));
    assert!(started_as["result"]["pid"].is_u64(), "{started_as}");
    home.set_machine(STOP_WAIT, json!({"Int": 10_000}));
    let read = lab::output(told(&in_time));
    assert_eq!(read["value"], json!({"Int": 10_000}));
    assert_eq!(lab::word(&told(&told_late)), "people.bad_proof");
    let began = Instant::now();
    let stopped = door::ask_waiting(&home.door, "stop", &json!({}), WAIT).unwrap();
    let held = began.elapsed();
    assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
    assert!(held < Duration::from_millis(2_000), "held for {held:?}");
    home.ended();

    home.open_supplied();
    assert_eq!(lab::word(&told(&never_told)), "people.bad_proof");
}
