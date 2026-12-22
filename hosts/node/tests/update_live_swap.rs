//! `<program> host update --now` while an engine serves on listeners the trusted host keeps: each engine is a program of
//! its own with the real `run` entry point.

use core_pack_api::base::register::Name;
use core_pack_api::{BodyForm, Declaration, Version};
use host_node::door::{self, SILENT_AFTER, inherited};
use host_node::program::{self, Linked};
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
        fs::write(bin.join("oneiron"), release("a")).unwrap();
        fs::set_permissions(bin.join("oneiron"), Permissions::from_mode(0o755)).unwrap();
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
