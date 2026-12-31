//! One local, keyed print turn. Only the supervisor sees the attachment and key.
//! The launcher supplies the trusted executables, private state and approved roots;
//! neither the contents of the worktree nor the printed kit supply commands.
use anyhow::{Context, Result, ensure};
use host_node::{door, hook};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, DirBuilder, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

#[derive(Clone)]
pub(crate) struct BoxTurn {
    pub program: PathBuf,
    pub harness: PathBuf,
    pub new: PathBuf,
    pub seats: PathBuf,
    pub lead_key: PathBuf,
    pub views: Vec<PathBuf>,
    pub place: String,
    pub room: String,
    pub thread: Option<String>,
    pub answers: Option<String>,
    pub lead: String,
    pub session: String,
    pub model: String,
    pub choices: String,
    pub task: String,
}

pub(crate) struct BoxOutcome {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub kept_turn: Option<String>,
    #[allow(dead_code)] // Read by the test of the company's turn alone.
    pub failure: Option<String>,
}

/// One run of a turn: the conversation its harness goes on with, and what the supervisor itself saw of the run,
/// whatever the report claims.
#[derive(Default)]
pub(crate) struct Run<'a> {
    pub conversation: Option<&'a str>,
    /// The box was started, so the harness may have run.
    pub launched: AtomicBool,
    /// The harness asked for a tool, so the model was served, or its workspace is not as it found it.
    pub worked: AtomicBool,
    /// The report of a harness that left no decision and its opening as it was.
    #[allow(dead_code)] // Read by the clock alone.
    pub unanswered: Option<Vec<u8>>,
}

impl Run<'_> {
    /// Work needs no tool: the box holds a shell, and the workspace is there to be written in. One that does not stand
    /// as the harness `found` it, or can no longer be read, was worked in.
    pub(super) fn compare(&self, workspace: &Path, found: [u8; 32]) {
        let same = check_tree(workspace).is_ok_and(|left| left == found);
        self.worked.fetch_or(!same, Ordering::AcqRel);
    }
}

#[allow(dead_code)] // The clock names the conversation; the test of the company's turn runs it without one.
pub(crate) fn run_boxed(t: &BoxTurn, allow_exec: &mut dyn FnMut() -> bool) -> BoxOutcome {
    run_boxed_as(t, &mut Run::default(), allow_exec)
}

pub(crate) fn run_boxed_as(
    t: &BoxTurn,
    run: &mut Run<'_>,
    allow_exec: &mut dyn FnMut() -> bool,
) -> BoxOutcome {
    let mut exit = None;
    let result = t.run(run, allow_exec, &mut exit);
    BoxOutcome {
        code: exit.and_then(|s| s.code()),
        signal: exit.and_then(|s| s.signal()),
        failure: result.as_ref().err().map(|e| format!("{e:#}")),
        kept_turn: result.ok(),
    }
}

// A rejected turn stays Incomplete. Retire its live hook mark as well: otherwise
// a later start may decide the harness died and post a completion on its behalf.
struct LiveStart<'a>(&'a BoxTurn);

impl Drop for LiveStart<'_> {
    fn drop(&mut self) {
        hook::close_open(&self.0.lead_key, &self.0.session);
    }
}

impl BoxTurn {
    fn run(
        &self,
        run: &mut Run<'_>,
        allow: &mut dyn FnMut() -> bool,
        exit: &mut Option<ExitStatus>,
    ) -> Result<String> {
        self.validate()?;
        let key_lock = File::open(&self.lead_key)?;
        key_lock.try_lock()?;
        let workspace = File::open(&self.new)?;
        workspace.try_lock()?;
        let key = door::OwnKey::open(&self.lead_key).map_err(anyhow::Error::msg)?;
        // All paths and the home binding above stay those of the installed kit.
        // Only a clock's own inbox session may answer elsewhere, and only a turn
        // the same key can still read. The hook, relay and readback move together.
        if run.conversation.is_some()
            && let Some(target) = host_node::clock::inbox::reply_target(&self.session, &self.task)?
        {
            let routed = Self {
                room: target.room.to_hex(),
                place: json!(target.place).to_string(),
                thread: target.thread.map(|id| id.to_hex()),
                answers: target.thread.and(target.message).map(|id| id.to_hex()),
                ..self.clone()
            };
            let args = json!({"room":target.room, "turn":target.turn});
            let read = routed.read_as_lead(&key, "talk.read.turn", args)?;
            let turn = &read["turn"];
            let thread = &turn["row"]["thread"];
            ensure!(
                target.place.is_inside(&serde_json::from_str(&self.place)?)
                    && turn["turn"] == json!(target.turn)
                    && turn["row"]["room"] == routed.room
                    && (*thread == json!(target.thread)
                        || (thread.is_null() && target.thread == Some(target.turn)))
                    && turn["messages"][0]["message"] == json!(target.message),
                "different inbox turn"
            );
            return routed.start(key, run, allow, exit);
        }
        self.start(key, run, allow, exit)
    }

    fn start(
        &self,
        key: door::OwnKey,
        run: &mut Run<'_>,
        allow: &mut dyn FnMut() -> bool,
        exit: &mut Option<ExitStatus>,
    ) -> Result<String> {
        ensure!(
            !hook::still_open(&self.lead_key, &self.session),
            "live session"
        );
        ensure!(self.read_turn(&key)?.is_none(), "session already used");

        let _live = LiveStart(self);
        let recall = self.hook(
            "start",
            json!({"prompt": self.task, "session_id": self.session}),
        )?;
        let opening = self.opening(&key)?;
        ensure!(allow(), "exec denied");

        let decision = self.new.join("DECISION.md");
        match fs::remove_file(&decision) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        let (output, found) = self.print(&recall, run, exit)?;
        let undecided = |e: &io::Error| e.kind() == io::ErrorKind::NotFound;
        if decision.symlink_metadata().is_err_and(|e| undecided(&e))
            && self.opening(&key)? == opening
        {
            run.compare(&self.new, found);
            run.unanswered = Some(output.clone());
        }
        ensure!(exit.is_some_and(|s| s.success()), "print failed");
        let report: Report = serde_json::from_slice(&output).context("invalid print report")?;
        ensure!(report.status == "SUCCESS", "unsuccessful print report");
        let said = regular_text(&decision).context("no fresh decision")?;
        ensure!(!said.trim().is_empty(), "empty decision");

        ensure!(self.opening(&key)? == opening, "opening changed");
        let end = self.hook(
            "end",
            json!({"asked":self.task, "said":said, "session_id":self.session}),
        )?;
        ensure!(
            end.lines()
                .any(|s| s == format!("kept turn {} in room {}", opening.id, self.room)),
            "hook did not keep opening"
        );
        self.verify_completion(&key, &opening, &said)?;
        Ok(opening.id)
    }

    // Read the exact id, not just the newest turn. A vault with exchange
    // support separates the speakers (and the seat/write accounting) for us.
    fn verify_completion(&self, key: &door::OwnKey, opening: &Turn, said: &str) -> Result<()> {
        let args = json!({"room":self.room,"turn":opening.id});
        let read = self.read_as_lead(key, "talk.read.turn", args)?;
        let closed = self.matching(&read["turn"])?.context("missing kept turn")?;
        ensure!(
            closed.id == opening.id && closed.end == "Complete",
            "wrong completion"
        );
        let tail = closed
            .text
            .strip_prefix(&opening.text)
            .context("opening changed")?;
        if let Some(exchange) = read.get("exchange") {
            let expected = json!([
                {"role":"external","parts":[{"kind":"text","payload":self.task}]},
                {"role":"lead","parts":[{"kind":"text","payload":said}]}
            ]);
            ensure!(*exchange == expected, "wrong recorded exchange");
        } else {
            // Earlier talk.read.turn returned the messages alone.
            ensure!(
                tail.starts_with(&format!("done and said: {said}\n")),
                "decision not kept"
            );
        }
        Ok(())
    }

    fn opening(&self, key: &door::OwnKey) -> Result<Turn> {
        let turn = self
            .read_turn(key)?
            .context("no opening for this session")?;
        ensure!(
            turn.end == "Incomplete" && hook::still_open(&self.lead_key, &self.session),
            "not open"
        );
        ensure!(
            turn.text.split_once("\nasked: ").map(|(_, task)| task) == Some(self.task.as_str()),
            "wrong task"
        );
        Ok(turn)
    }

    fn command(&self) -> Command {
        let mut cmd = isolated_command(&self.program);
        cmd.current_dir("/")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("ONEIRON_DOOR", &self.seats)
            .env("ONEIRON_PLACE", &self.place)
            .env("ONEIRON_ROOM", &self.room)
            .env("ONEIRON_SESSION", &self.session)
            .env("ONEIRON_HARNESS", "antigravity")
            .env("ONEIRON_MODEL", &self.model)
            .env("ONEIRON_REPLY_BUDGET", "8000")
            .arg("--as")
            .arg(&self.lead_key)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(thread) = &self.thread {
            cmd.env("ONEIRON_THREAD", thread);
        }
        cmd
    }

    fn hook(&self, event: &str, data: Value) -> Result<String> {
        let mut cmd = self.command();
        cmd.args(["hook", event]);
        if let Some(thread) = &self.thread {
            cmd.args(["--thread", thread]);
        }
        if let Some(answers) = &self.answers {
            cmd.args(["--answers", answers]);
        }
        let mut child = cmd.spawn()?;
        let written = child
            .stdin
            .take()
            .unwrap()
            .write_all(data.to_string().as_bytes());
        let result = child.wait_with_output()?;
        written?;
        ensure!(result.status.success(), "hook {event} failed");
        Ok(String::from_utf8(result.stdout)?)
    }
}

#[derive(Deserialize)]
struct Report {
    status: String,
}

#[derive(PartialEq)]
struct Turn {
    id: String,
    end: String,
    text: String,
}

impl BoxTurn {
    // Check the signed caller on every page and on the final readback.
    fn read_as_lead(&self, key: &door::OwnKey, verb: &str, args: Value) -> Result<Value> {
        let place: Value = serde_json::from_str(&self.place)?;
        let request = json!({"verb":verb, "place":place, "args":args});
        let (mut answer, _) = door::call_as(&self.seats, key, &request.to_string())?;
        let result = &mut answer["result"];
        ensure!(result["answer"] == "done", "room read refused");
        let actor = &result["receipt"]["actor"];
        ensure!(
            actor["kind"] == "Person" && actor["id"] == self.lead,
            "wrong seat"
        );
        Ok(result["output"].take())
    }

    // The session is a header field, not a substring of a prompt or another id.
    fn read_turn(&self, key: &door::OwnKey) -> Result<Option<Turn>> {
        let mut seen = HashSet::new();
        let mut after = Value::Null;
        let mut found = None;
        loop {
            let (verb, args) = match &self.thread {
                Some(thread) => (
                    "talk.read.thread",
                    json!({"room":self.room, "thread":thread, "after":after, "rows":64}),
                ),
                None => (
                    "talk.read.room",
                    json!({"room":self.room, "after":after, "rows":64, "order":"NewestFirst"}),
                ),
            };
            let page = self.read_as_lead(key, verb, args)?;
            for row in page["turns"].as_array().context("missing room turns")? {
                if let Some(turn) = self.matching(row)? {
                    ensure!(found.replace(turn).is_none(), "ambiguous session");
                }
            }
            after = page["next_after"].clone();
            if after.is_null() {
                return Ok(found);
            }
            ensure!(seen.insert(after.clone()), "room page repeated");
        }
    }

    fn matching(&self, row: &Value) -> Result<Option<Turn>> {
        if row["row"]["author"] != self.lead {
            return Ok(None);
        }
        ensure!(row["row"]["room"] == self.room, "wrong room");
        let mut text = String::new();
        for message in row["messages"].as_array().context("missing messages")? {
            text.push_str(message["text"].as_str().context("unread turn message")?);
        }
        if !text.starts_with(hook::OPENED)
            || text
                .lines()
                .nth(1)
                .and_then(|s| s.strip_prefix(hook::SESSION))
                != Some(&self.session)
        {
            return Ok(None);
        }
        ensure!(
            row["row"]["thread"].as_str() == self.thread.as_deref(),
            "wrong thread"
        );
        if let Some(message) = &self.answers {
            ensure!(row["row"]["answers"] == *message, "wrong answer link");
        }
        ensure!(row["end"] == row["row"]["end"], "inconsistent turn end");
        Ok(Some(Turn {
            id: row["turn"].as_str().context("missing turn id")?.into(),
            end: row["end"].as_str().context("missing end")?.into(),
            text,
        }))
    }
}

// Preserve only stdio through exec, including when the carrier owns files
// which it did not open with O_CLOEXEC. Keep Rust's exec error pipe until exec.
#[cfg(target_os = "linux")]
fn isolated_command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    unsafe extern "C" {
        fn close_range(first: u32, last: u32, flags: i32) -> i32;
    }
    const CLOSE_RANGE_CLOEXEC: i32 = 1 << 2;
    let mark_fds = || {
        // SAFETY: close_range takes only scalar arguments and sets flags in the child.
        if unsafe { close_range(3, u32::MAX, CLOSE_RANGE_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    };
    // SAFETY: after fork the callback only issues a syscall and checks errno.
    unsafe { cmd.pre_exec(mark_fds) };
    cmd
}

#[cfg(target_os = "macos")]
fn isolated_command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    let mark_fds = || {
        let mut rl = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: rl is writable; the fcntl operations below take only scalar arguments.
        if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut rl) } != 0 {
            return Err(io::Error::last_os_error());
        }
        for fd in 3..rl.rlim_cur.min(65_536) as i32 {
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            if flags < 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(libc::EBADF) {
                    continue;
                }
                return Err(err);
            }
            if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    };
    // SAFETY: after fork the callback uses only getrlimit, fcntl and errno.
    unsafe { cmd.pre_exec(mark_fds) };
    cmd
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn isolated_command(program: &Path) -> Command {
    Command::new(program)
}

fn regular_text(path: &Path) -> Result<String> {
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_file() && meta.nlink() == 1, "not a standalone file");
    Ok(fs::read_to_string(path)?)
}

fn field<'a>(made: &'a str, key: &str) -> Result<&'a str> {
    let mut fields = made.lines().filter_map(|s| s.strip_prefix(key));
    let value = fields.next().context("missing attachment field")?;
    ensure!(
        !value.is_empty() && fields.next().is_none(),
        "ambiguous attachment field"
    );
    Ok(value)
}

fn kit_entry(kit: &str, label: &str) -> Result<Value> {
    let mut entries = kit
        .lines()
        .zip(kit.lines().skip(1))
        .filter(|(l, _)| l.contains(label));
    let (_, line) = entries.next().context("missing local plugin entry")?;
    ensure!(entries.next().is_none(), "duplicate local plugin entry");
    Ok(serde_json::from_str(line)?)
}

impl BoxTurn {
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.session.is_empty() && self.session.len() <= 120,
            "invalid session"
        );
        ensure!(
            !self.session.contains(char::is_whitespace) && !self.session.contains(char::is_control),
            "invalid session"
        );
        ensure!(
            !self.session.starts_with(hook::DOOR_SESSION)
                && !self.session.starts_with(hook::HOOK_SESSION),
            "reserved session"
        );
        ensure!(
            !self.model.trim().is_empty()
                && !self.model.starts_with('-')
                && !self.model.contains(char::is_control),
            "invalid model"
        );
        ensure!(!self.task.trim().is_empty(), "empty task");
        for path in [&self.program, &self.harness] {
            let meta = path.metadata()?;
            ensure!(
                path.is_absolute() && meta.is_file() && meta.mode() & 0o111 != 0,
                "expected executable file"
            );
        }
        ensure!(
            self.new.canonicalize()? == self.new && self.new.is_dir(),
            "invalid workspace"
        );
        self.validate_attachment()?;
        // A keyed read alone would also work on the Owner's door.
        let probe = door::ask(
            &self.seats,
            "call",
            &json!({"verb":"people.read", "args":null}),
        )?;
        ensure!(
            probe["error"]["data"]["word"] == door::NOT_THE_OWNERS_SIDE,
            "not the seats endpoint"
        );
        Ok(())
    }

    pub(super) fn validate_attachment(&self) -> Result<()> {
        let meta = self.lead_key.symlink_metadata()?;
        ensure!(
            meta.is_dir() && meta.mode() & 0o077 == 0,
            "not a private key folder"
        );
        ensure!(
            self.lead_key.canonicalize()? == self.lead_key,
            "invalid key path"
        );
        ensure!(
            self.seats.canonicalize()? == self.seats
                && self.seats.symlink_metadata()?.file_type().is_socket(),
            "not a seats socket"
        );
        let root = self
            .lead_key
            .parent()
            .context("missing attachment directory")?;
        let name = self
            .lead_key
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("lead-"))
            .context("not a lead key")?;
        let record = root.join(format!("lead-{name}.made"));
        let kit = root.join(format!("attach-{name}.antigravity.txt"));
        let carrier = root.join(format!("carrier-{name}"));
        let carrier_record = root.join(format!("carrier-{name}.made"));
        if carrier_record.try_exists()? {
            let other = regular_text(&carrier_record)?;
            ensure!(
                field(&other, "person=")? != self.lead,
                "carrier is not a lead"
            );
        }
        self.validate_mounts(&[
            &carrier,
            &carrier_record,
            &record,
            &kit,
            &self.lead_key,
            &self.seats,
            &self.program,
            &self.harness,
            &self.program.canonicalize()?,
            &self.harness.canonicalize()?,
        ])?;
        for path in [&record, &kit] {
            let data = path.symlink_metadata()?;
            ensure!(
                data.uid() == meta.uid() && data.mode() & 0o022 == 0,
                "unprotected attachment"
            );
        }
        let made = regular_text(&record)?;
        ensure!(field(&made, "company=")? == name, "different company");
        ensure!(field(&made, "person=")? == self.lead, "different lead");
        ensure!(field(&made, "room=")? == self.room, "different room");
        ensure!(field(&made, "place=")? == self.place, "different place");
        self.check_kit(name, &regular_text(&kit)?)
    }

    fn validate_mounts(&self, private_paths: &[&Path]) -> Result<()> {
        for path in [&self.new].into_iter().chain(&self.views) {
            ensure!(path.canonicalize()? == *path, "alias mount");
            for private in private_paths {
                ensure!(
                    !path.starts_with(private) && !private.starts_with(path),
                    "private path overlaps mount"
                );
            }
        }
        Ok(())
    }

    fn check_kit(&self, name: &str, kit: &str) -> Result<()> {
        let mut header = kit.lines();
        let first = header.next().context("empty kit")?;
        ensure!(
            first.starts_with(&format!("attached: the company {name} to the vault ")),
            "wrong company kit"
        );
        // A lead attached before each machine made its own key keeps a kit that says so in the older words.
        let key = self.lead_key.display();
        let bound = [
            format!("a key of its own on each machine, made there ({key} on A ("),
            format!("its key folder {key} on A ("),
        ];
        let lead = format!(
            "its lead is the person {} (an agent, the role member at the company's place), ",
            self.lead
        );
        ensure!(
            first
                .split_once(&lead)
                .is_some_and(|(_, rest)| bound.iter().any(|words| rest.starts_with(words))),
            "wrong kit lead or key"
        );
        ensure!(
            first.contains(&format!("the company's room is {}, the Owner ", self.room)),
            "wrong kit room"
        );
        ensure!(
            !first.ends_with(&format!("the Owner {} in it", self.lead)),
            "Owner is not a lead"
        );
        let place = format!("the company's place: {}", self.place);
        let door = format!("the company's door on A: {} (", self.seats.display());
        ensure!(header.next() == Some(place.as_str()), "wrong kit place");
        ensure!(
            header.next().is_some_and(|line| line.starts_with(&door)),
            "wrong kit door"
        );
        let plugin = kit_entry(kit, "/plugins/oneiron-vault/plugin.json:")?;
        ensure!(
            plugin["name"] == "oneiron-vault" && plugin["version"] == "1.0.0",
            "wrong plugin"
        );
        let config = kit_entry(
            kit,
            "/plugins/oneiron-vault/mcp_config.json, for a harness on A ",
        )?;
        let local = &config["mcpServers"]["oneiron"];
        let model = &local["env"]["ONEIRON_MODEL"];
        ensure!(
            model == "unknown" || model == &self.model,
            "wrong kit model"
        );
        let env = json!({
            "ONEIRON_DOOR":self.seats, "ONEIRON_PLACE":self.place, "ONEIRON_ROOM":self.room,
            "ONEIRON_HARNESS":"antigravity", "ONEIRON_MODEL":model, "ONEIRON_REPLY_BUDGET":"8000"
        });
        let expected =
            json!({"command":self.program,"args":["--as", self.lead_key, "mcp"],"env":env});
        ensure!(
            config == json!({"mcpServers":{"oneiron":expected}}),
            "local kit binding differs"
        );
        Ok(())
    }
}

// The plugin contains just an isolated stdio adapter. There is no launcher,
// identity, key folder or door address on the workspace side of this socket.
const BRIDGE: &str = r#"import os, socket, sys, threading
s = socket.socket(socket.AF_UNIX)
s.connect('/run/mcp')
def feed():
    while block := os.read(0, 65536):
        s.sendall(block)
    s.shutdown(socket.SHUT_WR)
threading.Thread(target=feed, daemon=True).start()
while block := s.recv(65536):
    sys.stdout.buffer.write(block)
    sys.stdout.buffer.flush()
"#;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The private folder of a session's print, known from the session alone: whoever outlives a killed supervisor can
/// take it away.
pub(crate) fn scratch(session: &str) -> PathBuf {
    let name = core_base::hex::encode(&core_base::fingerprint::file_hash(session.as_bytes()));
    Path::new("/tmp").join(format!("print-{name}"))
}

impl Scratch {
    fn new(session: &str) -> Result<Self> {
        let path = scratch(session);
        DirBuilder::new().mode(0o700).create(&path)?;
        let here = Self(path);
        let plugin = here.0.join("agents/plugins/oneiron-vault");
        fs::create_dir_all(&plugin)?;
        fs::create_dir(here.0.join("empty"))?;
        let manifest = json!({
            "name":"oneiron-vault", "version":"1.0.0", "description":"The lead's keyed vault tools"
        });
        let server = json!({"command":"/usr/bin/python3", "args":["-I","-c",BRIDGE], "env":{}});
        let config = json!({"mcpServers":{"oneiron":server}});
        fs::write(plugin.join("plugin.json"), manifest.to_string())?;
        fs::write(plugin.join("mcp_config.json"), config.to_string())?;
        Ok(here)
    }
}

// No pre-existing sockets or links to host files through a writable tree.
// Symlinks resolve inside the new root; never follow them during setup.
//
// The answer is one hash of all that stands there: each name with its type, mode, length, target and time of change
// (ctime). No file is read for it: every write, rename and new mode moves that time, a folder's moves with what is
// made or removed in it, and nothing in a box can set it back.
pub(super) fn check_tree(path: &Path) -> Result<[u8; 32]> {
    let meta = path.symlink_metadata()?;
    let changed = (meta.ctime(), meta.ctime_nsec());
    let mut stands = format!("{:o} {} {changed:?} ", meta.mode(), meta.size()).into_bytes();
    if meta.is_dir() {
        let mut inside = BTreeMap::new();
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            ensure!(
                entry.file_name() != door::OWN_KEY_FILE,
                "key folder in mount"
            );
            inside.insert(entry.file_name(), check_tree(&entry.path())?);
        }
        for (name, below) in inside {
            stands.extend([name.as_bytes(), b"/", &below].concat());
        }
    } else if meta.is_symlink() {
        stands.extend(fs::read_link(path)?.as_os_str().as_bytes());
    } else {
        ensure!(meta.is_file() && meta.nlink() == 1, "unsafe mount entry");
    }
    Ok(core_base::fingerprint::file_hash(&stands))
}

fn mount_point(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            ensure!(path.symlink_metadata()?.is_dir(), "unsafe mount point");
        }
        other => other?,
    }
    Ok(())
}

// This box runs the local x86-64 print stand-in and stdio adapter. Do not
// mount all of /usr/lib: it also contains host services and SSH helpers.
fn runtime(cmd: &mut Command, empty: &Path) -> Result<()> {
    let python = Path::new("/usr/bin/python3").canonicalize()?;
    let version = python
        .file_name()
        .and_then(|name| name.to_str())
        .context("missing Python runtime")?;
    let lib = Path::new("/usr/lib");
    for name in [
        version,
        &format!("lib{version}.so.1.0"),
        "ld-linux-x86-64.so.2",
        "libc.so.6",
        "libm.so.6",
        "libcap.so.2",
        "libncursesw.so.6",
        "libreadline.so.8",
        "libpcre2-8.so.0",
        "libgcc_s.so.1",
        "libbz2.so.1.0",
        "liblzma.so.5",
        "libz.so.1",
        "libcrypto.so.3",
        "libffi.so.8",
        "libzstd.so.1",
    ] {
        let path = lib.join(name);
        cmd.arg("--ro-bind").arg(&path).arg(&path);
    }
    cmd.arg("--ro-bind")
        .arg(empty)
        .arg(lib.join(version).join("site-packages"));
    for name in [
        "python3", "env", "sh", "bash", "cat", "ls", "mkdir", "touch", "rm", "sleep", "grep",
        "readlink",
    ] {
        let path = Path::new("/usr/bin").join(name);
        cmd.arg("--ro-bind").arg(&path).arg(&path);
    }
    Ok(())
}

impl BoxTurn {
    /// The box, and its workspace as the harness will find it.
    fn sandbox(&self, dir: &Path, conversation: Option<&str>) -> Result<(Command, [u8; 32])> {
        let agents = self.new.join(".agents");
        let hidden = self.new.join(".oneiron");
        mount_point(&agents)?;
        mount_point(&hidden)?;
        let found = check_tree(&self.new)?;
        // Bubblewrap looks its first child up by number in /proc. Inside the clock's guard those numbers are a new
        // namespace's while /proc is still the host's, so it gets a namespace with a /proc of its own, which nothing
        // else sees. That namespace ends with the front process, so a box that fails early leaves nothing behind.
        let mut cmd = isolated_command(Path::new("/usr/bin/unshare"));
        cmd.current_dir("/").env_clear().args([
            "--user",
            "--map-current-user",
            "--pid",
            "--mount-proc",
            "--kill-child",
            "--fork",
            "--",
            "/usr/bin/bwrap",
            "--unshare-all",
            "--unshare-user",
            "--disable-userns",
            "--die-with-parent",
            "--new-session",
            "--cap-drop",
            "ALL",
            "--hostname",
            "print",
            "--proc",
            "/proc",
            "--remount-ro",
            "/proc",
            "--dev",
            "/dev",
            "--remount-ro",
            "/dev",
            "--clearenv",
            "--setenv",
            "PATH",
            "/usr/bin:/bin",
            "--setenv",
            "HOME",
            "/profile",
            "--dir",
            "/profile",
            "--symlink",
            "usr/lib",
            "/lib",
            "--symlink",
            "usr/lib",
            "/lib64",
            "--symlink",
            "usr/bin",
            "/bin",
        ]);
        if let Some(thread) = &self.thread {
            cmd.args(["--setenv", "ONEIRON_THREAD", thread]);
        }
        runtime(&mut cmd, &dir.join("empty"))?;
        for view in &self.views {
            ensure!(
                !view.starts_with(&self.new) && !self.new.starts_with(view),
                "workspace overlaps view"
            );
            check_tree(view)?;
            cmd.arg("--ro-bind").arg(view).arg(view);
        }
        cmd.arg("--ro-bind")
            .arg(&self.harness)
            .arg("/print")
            .arg("--ro-bind")
            .arg(dir.join("socket"))
            .arg("/run/mcp")
            .arg("--bind")
            .arg(&self.new)
            .arg(&self.new)
            .arg("--ro-bind")
            .arg(dir.join("empty"))
            .arg(hidden)
            .arg("--ro-bind")
            .arg(dir.join("agents"))
            .arg(agents)
            .args(["--remount-ro", "/", "--chdir"])
            .arg(&self.new)
            .args(["--", "/print", "-p", &self.model])
            .args(conversation.iter().flat_map(|id| ["--resume", *id]))
            .stdin(File::open(dir.join("brief"))?)
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        Ok((cmd, found))
    }

    /// The report the harness left, and the workspace as it found it.
    fn print(
        &self,
        recall: &str,
        run: &Run<'_>,
        exit: &mut Option<ExitStatus>,
    ) -> Result<(Vec<u8>, [u8; 32])> {
        let dir = Scratch::new(&self.session)?;
        let listener = UnixListener::bind(dir.0.join("socket"))?;
        listener.set_nonblocking(true)?;
        let input = format!("{recall}\n{}\n{}", self.choices, self.task);
        fs::write(dir.0.join("brief"), input)?;
        let (mut sandbox, found) = self.sandbox(&dir.0, run.conversation)?;
        let mut harness = Reap(sandbox.spawn()?);
        run.launched.store(true, Ordering::Release);
        let mut stdout = harness.0.stdout.take().unwrap();
        thread::scope(|scope| {
            let output = scope.spawn(move || {
                let mut bytes = Vec::new();
                stdout
                    .by_ref()
                    .take(MAX_REPORT + 1)
                    .read_to_end(&mut bytes)?;
                io::copy(&mut stdout, &mut io::sink())?;
                ensure!(bytes.len() as u64 <= MAX_REPORT, "oversize print report");
                Ok(bytes)
            });
            let status = self.supervise(&mut harness.0, listener, &run.worked);
            drop(harness);
            *exit = Some(status?);
            output.join().unwrap()
        })
        .map(|report| (report, found))
    }

    // Accept at most once. Bubblewrap's PID 1 exits with the print process:
    // the kernel kills its entire namespace (even setsid descendants), closing
    // the box's copy of the channel. Stop the host side before joining the relay.
    fn supervise(
        &self,
        harness: &mut Child,
        listener: UnixListener,
        worked: &AtomicBool,
    ) -> Result<ExitStatus> {
        let peer = loop {
            if let Some(status) = harness.try_wait()? {
                return Ok(status);
            }
            match listener.accept() {
                Ok((peer, _)) => break peer,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(e) => return Err(e.into()),
            }
        };
        drop(listener);
        let mut server = Reap(
            self.command()
                .args(["mcp", "--tools", COMPANY_TOOLS])
                .spawn()?,
        );
        let input = server.0.stdin.take().unwrap();
        let output = server.0.stdout.take().unwrap();
        thread::scope(|scope| {
            let bridge = scope.spawn(|| {
                let result = self.relay(&peer, input, BufReader::new(output), worked);
                let _ = peer.shutdown(std::net::Shutdown::Both);
                result
            });
            let status = harness.wait();
            let _ = peer.shutdown(std::net::Shutdown::Both);
            drop(server);
            bridge.join().unwrap()?;
            Ok(status?)
        })
    }
}

const MAX_REPORT: u64 = 1 << 20;

struct Reap(Child);

impl Drop for Reap {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// The MCP server normally accepts an optional place override and even dotted
// verb names. Keep the printed turn on the lead's place and room, and reserve
// posting/completing turns and the program pack's runs to the supervisor.
// These are the flat tools; Code Mode's own tools (`execute`, `resume`, `help`)
// stand beside them whenever the lead holds `codemode.execute` (good defaults
// B5/B7, 28 Dec 2026: Code Mode is the default way an agent works, a lead too).
const COMPANY_TOOLS: &str =
    "notes,memory.read_document_at,memory.edit_document,talk.read.room,people.read";

/// Code Mode's own tools at the MCP door. A program's calls are the lead's own,
/// each judged by the Gate under the lead's Grant; the relay pins the run's
/// place to the lead's as it pins every other call's.
const CODE_MODE_TOOLS: [&str; 3] = ["execute", "resume", "help"];

fn tool(name: &str) -> bool {
    let name = name.replace('.', "_");
    name.starts_with("notes_")
        || CODE_MODE_TOOLS.contains(&name.as_str())
        || matches!(
            name.as_str(),
            "memory_read_document_at"
                | "memory_edit_document"
                | "talk_read_room"
                | "people_read"
                | "reply_more"
                | "start_map"
        )
}

impl BoxTurn {
    fn permitted(&self, params: &Value) -> Result<bool> {
        let args = &params["arguments"];
        let place: Value = serde_json::from_str(&self.place)?;
        // MCP also accepts JSON encoded as a string. Forward only structured
        // input so a second parse cannot introduce a different room.
        let name = params["name"].as_str().unwrap_or_default();
        let input = &args["args"];
        let room = &input["room"];
        Ok(tool(name)
            && (args.is_object() || args.is_null())
            && (args["place"].is_null() || args["place"] == place)
            && !input.is_string()
            && (room.is_null() || room == &self.room)
            && (name.replace('.', "_") != "talk_read_room" || room == &self.room))
    }

    fn relay(
        &self,
        mut peer: &UnixStream,
        mut input: impl Write,
        mut output: impl BufRead,
        worked: &AtomicBool,
    ) -> Result<()> {
        let mut reader = BufReader::new(peer);
        loop {
            let mut line = String::new();
            if reader.by_ref().take(MAX_REPORT).read_line(&mut line)? == 0 {
                return Ok(());
            }
            ensure!(line.ends_with('\n'), "incomplete MCP request");
            let msg: Value = serde_json::from_str(&line)?;
            let Some(id) = msg.get("id").filter(|id| !id.is_null()) else {
                continue;
            };
            let method = &msg["method"];
            worked.fetch_or(method == "tools/call", Ordering::AcqRel);
            let mut reply = if method == "tools/call" && !self.permitted(&msg["params"])? {
                let content = json!([{"type":"text", "text":"outside this company turn"}]);
                json!({"jsonrpc":"2.0", "id":id, "result":{"isError":true, "content":content}})
            } else {
                writeln!(input, "{msg}")?;
                input.flush()?;
                line.clear();
                output.read_line(&mut line)?;
                serde_json::from_str(&line)?
            };
            if method == "tools/list"
                && let Some(list) = reply["result"]["tools"].as_array_mut()
            {
                list.retain(|entry| entry["name"].as_str().is_some_and(tool));
            }
            writeln!(peer, "{reply}")?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Guards against a boxed turn mounting a folder that covers the lead key folder.
    #[test]
    fn a_mount_overlapping_a_private_path_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let lead_key = base.join("lead-key");
        let inside = lead_key.join("sub");
        let workspace = base.join("workspace");
        let view = base.join("view");
        for dir in [&lead_key, &inside, &workspace, &view] {
            fs::create_dir_all(dir).unwrap();
        }
        let turn = |new: PathBuf, views: Vec<PathBuf>| BoxTurn {
            program: base.join("program"),
            harness: base.join("harness"),
            new,
            seats: base.join("seats"),
            thread: None,
            answers: None,
            lead_key: lead_key.clone(),
            views,
            place: "place".into(),
            room: "room".into(),
            lead: "lead".into(),
            session: "session".into(),
            model: "model".into(),
            choices: "choices".into(),
            task: "task".into(),
        };
        assert!(
            turn(workspace.clone(), vec![view])
                .validate_mounts(&[&lead_key])
                .is_ok()
        );
        for overlapping in [
            turn(workspace.clone(), vec![base.clone()]),
            turn(workspace.clone(), vec![inside.clone()]),
            turn(base.clone(), vec![]),
        ] {
            let err = overlapping.validate_mounts(&[&lead_key]).unwrap_err();
            assert!(
                err.to_string().contains("private path overlaps mount"),
                "{err}"
            );
        }
    }

    #[test]
    fn company_tools_selector_matches_allowlist() {
        let selectors: Vec<&str> = COMPANY_TOOLS.split(',').collect();
        assert!(!selectors.is_empty());
        for selector in &selectors {
            assert!(!selector.is_empty() && *selector == selector.trim());
            if selector.contains('.') {
                assert!(tool(selector), "selector {selector} not allowed by tool()");
                assert!(
                    tool(&selector.replace('.', "_")),
                    "underscore form of {selector} not allowed by tool()"
                );
            } else {
                assert!(
                    tool(&format!("{selector}.create")) && tool(&format!("{selector}_list")),
                    "pack selector {selector} not allowed by tool()"
                );
            }
        }
        assert!(selectors.contains(&"notes"));
        assert!(tool("notes.create") && tool("notes_list"));
        assert!(tool("reply_more") && tool("start_map"));
        // B7: a lead keeps Code Mode; its flat verbs stay the narrow list above.
        for code_mode in ["execute", "resume", "help"] {
            assert!(tool(code_mode), "{code_mode} hidden from the lead");
        }
        assert!(!tool("call") && !tool("codemode_execute") && !tool("talk_turn_post"));
        for forbidden in ["talk.turn.post", "program.run"] {
            assert!(
                !selectors.contains(&forbidden),
                "{forbidden} in COMPANY_TOOLS"
            );
            assert!(
                !COMPANY_TOOLS.contains(forbidden),
                "{forbidden} in COMPANY_TOOLS"
            );
            assert!(!tool(forbidden), "{forbidden} allowed by tool()");
            assert!(
                !tool(&forbidden.replace('.', "_")),
                "underscore form of {forbidden} allowed by tool()"
            );
        }
    }

    /// B7 (good defaults, 28 Dec 2026): a boxed lead calls Code Mode's tools, and the relay still
    /// pins each call to the lead's own place: a run at another place is refused as any call is.
    #[test]
    fn a_lead_runs_code_mode_at_its_own_place_only() {
        let base = PathBuf::from("/nonexistent-company-turn");
        let own = json!({"world": "w1"});
        let turn = BoxTurn {
            program: base.join("program"),
            harness: base.join("harness"),
            new: base.join("new"),
            seats: base.join("seats"),
            thread: None,
            answers: None,
            lead_key: base.join("lead-key"),
            views: vec![],
            place: own.to_string(),
            room: "room".into(),
            lead: "lead".into(),
            session: "session".into(),
            model: "model".into(),
            choices: "choices".into(),
            task: "task".into(),
        };
        let permitted = |name: &str, arguments: Value| {
            turn.permitted(&json!({"name": name, "arguments": arguments}))
                .unwrap()
        };
        assert!(permitted("execute", json!({"code": "finish(input)"})));
        assert!(permitted(
            "execute",
            json!({"code": "finish(input)", "place": own})
        ));
        assert!(!permitted(
            "execute",
            json!({"code": "finish(input)", "place": {"world": "w2"}})
        ));
        assert!(permitted("resume", json!({"run_ref": "01ab"})));
        assert!(permitted("help", json!({"path": "notes.find"})));
        assert!(permitted("help", Value::Null));
        assert!(
            !permitted("execute", json!("{\"code\": \"finish(input)\"}")),
            "a text args is not forwarded"
        );
        assert!(
            !permitted("talk_turn_post", json!({"args": {}})),
            "posting stays the supervisor's"
        );
        assert!(
            !permitted("call", json!({"verb": "talk.turn.post"})),
            "no dispatcher past the list"
        );
    }
}
