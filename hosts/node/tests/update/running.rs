//! The trusted host owns both listeners across engine restarts.

use super::{WAIT, linked};
use core_pack_api::{BodyForm, Declaration, Version, base::register::Name};
use host_node::door::{self, SILENT_AFTER, inherited};
use host_node::program::{self, Linked};
use serde_json::{Value, json};
use std::fs::{self, Permissions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub(super) const NODE: &str = env!("CARGO_BIN_EXE_host-node");

pub(super) fn until(note: &str, mut ready: impl FnMut() -> bool) {
    proofs_host::program::wait_within(WAIT, note, || ready().then_some(()));
}

pub(super) fn marker(name: &'static str) -> Linked {
    let mut marker = Declaration::new(Name::new(name), Version::new(1, 0, 0));
    marker.body = BodyForm::Compiled;
    Linked::default().declaration(marker)
}

pub(super) fn serve(words: &[&str]) {
    assert_eq!(
        program::main_on("engine", linked, |_| {}, words),
        std::process::ExitCode::SUCCESS
    );
    fs::write(format!("closed-{}", std::process::id()), "").unwrap();
}

pub(super) fn release(role: &str) -> String {
    // Both launchers enter the parent module's child test, also in aggregate test binaries.
    let parent = module_path!().strip_suffix("::running").unwrap();
    let test = parent
        .split_once("::")
        .map_or("update_engine".to_owned(), |(_, path)| {
            format!("{path}::update_engine")
        });
    format!(
        r#"#!/bin/sh
export ENGINE={role}
export RUN_WORDS="$(printf '%s\n' "$@")"
exec "$TEST_ENGINE" --exact {test} --nocapture
"#
    )
}

pub(super) fn ask(path: &Path, method: &str, params: Value) -> Value {
    let answer = door::ask_waiting(path, method, &params, SILENT_AFTER).unwrap();
    assert!(answer.get("result").is_some(), "{answer}");
    answer["result"].clone()
}

pub(super) fn finish(mut child: Child) -> Output {
    until("process exit", || child.try_wait().unwrap().is_some());
    child.wait_with_output().unwrap()
}

pub(super) struct Home {
    pub(super) root: tempfile::TempDir,
    pub(super) owner: PathBuf,
    pub(super) seats: PathBuf,
    pub(super) listeners: Vec<UnixListener>,
    pub(super) a: Option<Child>,
}

impl Home {
    pub(super) fn new() -> Self {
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
        Self {
            root,
            owner,
            seats,
            listeners,
            a: None,
        }
    }

    pub(super) fn start_a(&mut self) {
        let log = fs::File::options()
            .append(true)
            .create(true)
            .open(self.at("a.log"))
            .unwrap();
        let mut engine = self.command(&self.at(".oneiron/bin/oneiron"));
        engine
            .current_dir(self.root.path())
            .arg("run")
            .args([self.at("data"), self.at("keys")])
            .arg("--seats")
            .arg(&self.seats)
            .args(["--code-fence", "none"])
            .stdout(Stdio::null())
            .stderr(log);
        self.a = Some(inherited::spawn(engine, &self.listeners).unwrap());
    }

    pub(super) fn command(&self, program: &Path) -> Command {
        let mut cmd = Command::new(program);
        cmd.env("TEST_ENGINE", std::env::current_exe().unwrap())
            .env("HOME", self.root.path())
            .env(door::DOOR_VAR, &self.owner);
        cmd
    }

    pub(super) fn at(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    pub(super) fn update_on(&self, words: &[&str], listeners: &[UnixListener]) -> Child {
        let mut cmd = self.command(Path::new(NODE));
        cmd.args(["host", "update"])
            .args(words)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        inherited::spawn(cmd, listeners).unwrap()
    }

    pub(super) fn serves(&self, name: &str) {
        for path in [&self.owner, &self.seats] {
            let linked = ask(path, "linked", json!({}));
            assert_eq!(linked["packs"][0]["name"], name);
        }
    }

    pub(super) fn reaped_a(&mut self) {
        let ended = finish(self.a.take().expect("A was launched"));
        assert!(ended.status.success(), "{ended:?}");
    }

    pub(super) fn drained(&mut self) {
        self.reaped_a();
        until("B has started but is not serving yet", || {
            self.at("starting").exists()
        });
    }

    // A has exited and B has not opened the vault. No reconnect or retry is allowed.
    pub(super) fn between(&self, expected: &str) {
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

    pub(super) fn stop(&self) {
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
        let _ = fs::write(self.at("end-run"), "");
        if let Some(child) = &mut self.a {
            let _ = child.kill();
            let _ = child.wait();
        }
        if thread::panicking() {
            // A successor may still serve after a failed assertion.
            let _ = door::ask_waiting(&self.owner, "stop", &json!({}), Duration::from_millis(200));
            let log = fs::read_to_string(self.at("a.log"));
            eprintln!("A said:\n{}", log.unwrap_or_default());
        }
    }
}
