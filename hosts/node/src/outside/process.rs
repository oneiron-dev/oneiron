//! The port that runs one program on this machine for the pack `program` (its port `program.process`): one
//! `sh -c` line, in the worktree the request names, with this host's own environment and the pairs the request
//! adds. It waits until the program ends, so the host program hands it in wrapped (`super::Beside`): its send runs
//! on a thread beside the host's loop, and the door answers while the program runs. It has no deadline and no cap.
//! A program that is not the Owner's own (a seat's: `"owners"` false, as the pack `program` asks it) runs BEHIND THE
//! FENCE (row program-run-fenced): this program's sandbox runner (`sandbox-run --sh`, [`crate::sandbox_run`]) runs the
//! line behind `host.fence.linux_landlock_run` with the worktree as the run's folder: it reads the system's folders
//! and the worktree, writes the worktree alone, makes no socket and sees no process of the host; its environment is
//! the request's pairs alone. Bubblewrap ([`super::Confine`], row seat-sandbox) is not around it: the fence reaches
//! less. A machine where the fence is not proved runs nothing (the answer's `refused` names it). A request that does
//! not ask for the fence (a seat's landing program, the pack's `land.sh`, which runs its done command through the same
//! runner itself; the git bridge's worktree) is started confined by bubblewrap as before. The Owner's own program runs as the host's user, as he runs his programs. The program leads its own
//! process group, and a host that goes while it runs takes that group with it. Every program started here finds this
//! program in `ONEIRON_PROGRAM` (the landing's way to the runner).
//!
//! The request's body is JSON: `{"worktree","command","env","keep","tree","owners","fenced"}` (`fenced`: a seat's run
//! that goes behind the fence; a request that does not say it, as the git bridge's, runs confined as before). The answer's body is JSON too:
//! `{"exit","millis","out","err","tree","fence","admitted","refused"}` (`admitted`: the set the Owner admitted beyond
//! the fence, row fence-carries-real-done-command; the request's `admit` names it), where `out` and `err` are the last `keep` lines of the two
//! outputs, `exit` is null when the program was ended by a signal or did not run, `fence` the name of the fence it ran
//! behind (none: the Owner's own) and `refused` the fence's refusal when nothing ran. With `"tree": true` the port reads, BEFORE the program
//! starts, the commit the worktree stands at and whether its tracked files differ from it (`git`), and answers it as
//! `{"commit","changed"}`: the tree the run is a receipt of. Null: the worktree is no git tree.
//!
//! A KEPT JOB (row a-residents-long-command-runs-as-a-kept-job-its-end-wakes-it): with `"live": true` the run's output can
//! be read by stretches while it runs (the local operation `program.process.output`); `{"stop":"<act>"}`, in the place
//! of a run, ends the run of that act, its whole group of processes with it, and its answer's `exit` is then null with
//! no `refused`; the local operation `program.process.digest` reads the inputs of a step (`super::step_inputs`).

use super::confine::{BWRAP, Confine};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::host::LocalPort;
use core_pack_api::FarAnswer;
use core_secret::PublicKey;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Instant;

/// WHO EACH KEY SPEAKS FOR (row carriage-carries-own-key-only): every key bound to a person who is in, with that
/// person, as the vault's People's part stood at one commit (`core_gate::Gate::speaking_keys`). The host writes it
/// before each tick and each call when its commit moved; the process port reads it, on whatever thread it sends, to
/// carry a key folder into a seat's fenced run only for the person who asked the run. Never written: no key speaks.
#[derive(Clone, Debug, Default)]
struct SpeakersState {
    seq: Option<u64>,
    machine: Option<Id>,
    keys: BTreeMap<PublicKey, Id>,
    disclaim_responsibility: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Speakers(Arc<RwLock<SpeakersState>>);

impl Speakers {
    /// True when what is kept was not read at the commit `seq`.
    pub fn stale_at(&self, seq: u64) -> bool {
        self.0.read().unwrap_or_else(PoisonError::into_inner).seq != Some(seq)
    }
    /// True when what is kept was not read at `(seq, machine)`.
    pub fn stale_for(&self, seq: u64, machine: Id) -> bool {
        let guard = self.0.read().unwrap_or_else(PoisonError::into_inner);
        guard.seq != Some(seq) || guard.machine != Some(machine)
    }
    /// Keeps `keys` as read at the commit `seq`, in place of what was kept.
    pub fn set(&self, seq: u64, keys: impl IntoIterator<Item = (PublicKey, core_people::PersonId)>) {
        let keys = keys.into_iter().map(|(key, person)| (key, person.0)).collect();
        let mut guard = self.0.write().unwrap_or_else(PoisonError::into_inner);
        guard.seq = Some(seq);
        guard.keys = keys;
    }
    /// Keeps `keys` and the effective value of `sandbox.unproven_fence.disclaim_responsibility`
    /// as read at the commit `seq`.
    pub fn set_with_disclaim(
        &self,
        seq: u64,
        keys: impl IntoIterator<Item = (PublicKey, core_people::PersonId)>,
        disclaim_responsibility: bool,
    ) {
        let keys = keys.into_iter().map(|(key, person)| (key, person.0)).collect();
        let mut guard = self.0.write().unwrap_or_else(PoisonError::into_inner);
        guard.seq = Some(seq);
        guard.keys = keys;
        guard.disclaim_responsibility = disclaim_responsibility;
    }
    /// Keeps `keys` and `disclaim_responsibility` as read at `(seq, machine)`.
    pub fn set_for_machine(
        &self,
        seq: u64,
        machine: Id,
        keys: impl IntoIterator<Item = (PublicKey, core_people::PersonId)>,
        disclaim_responsibility: bool,
    ) {
        let keys = keys.into_iter().map(|(key, person)| (key, person.0)).collect();
        let mut guard = self.0.write().unwrap_or_else(PoisonError::into_inner);
        guard.seq = Some(seq);
        guard.machine = Some(machine);
        guard.keys = keys;
        guard.disclaim_responsibility = disclaim_responsibility;
    }
    /// The person `key` speaks for, as last kept; none: it speaks for nobody.
    pub fn person_of(&self, key: &PublicKey) -> Option<Id> {
        self.0.read().unwrap_or_else(PoisonError::into_inner).keys.get(key).copied()
    }
    /// Whether `sandbox.unproven_fence.disclaim_responsibility` is ON for this machine (`false` by default).
    pub fn disclaim_responsibility(&self) -> bool {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .disclaim_responsibility
    }
}

/// The runs this port has started and has not seen end, by the act each was asked under. Its clones share them.
#[derive(Clone, Debug, Default)]
struct Runs(Arc<Mutex<BTreeMap<Id, Running>>>);

#[derive(Debug, Default)]
struct Running {
    /// The input of the run's watcher ([`WATCH`]): closed, the watcher ends the run's whole group of processes.
    watched: Option<ChildStdin>,
    /// The file a kept job's output comes to while its program prints it.
    output: Option<PathBuf>,
    stopped: bool,
}

impl Runs {
    fn kept(&self) -> MutexGuard<'_, BTreeMap<Id, Running>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends the run of `act`: now, or as soon as it starts.
    fn stop(&self, act: Id) {
        let mut runs = self.kept();
        let run = runs.entry(act).or_default();
        run.stopped = true;
        run.watched = None;
    }

    fn is_stopped(&self, act: Id) -> bool {
        self.kept().get(&act).is_some_and(|run| run.stopped)
    }

    fn started(&self, act: Id, watched: Option<ChildStdin>, output: Option<PathBuf>) {
        let mut runs = self.kept();
        let run = runs.entry(act).or_default();
        run.watched = watched.filter(|_| !run.stopped);
        run.output = output;
    }

    /// The run of `act` has ended. What is handed back still holds the watcher's input open.
    fn ended(&self, act: Id) -> Running {
        self.kept().remove(&act).unwrap_or_default()
    }
}

/// How many bytes of a running job's output one read hands out at most.
const STRETCH: u64 = 64 << 10;

fn not_here<W: Into<String>>(why: W) -> Refusal {
    Refusal::new(core_gate::words::NOT_AVAILABLE_HERE, why.into())
}

fn sent(body: &serde_json::Value) -> SendOutcome {
    let answer = FarAnswer {
        status: 200,
        body: body.to_string().into_bytes(),
        headers: Vec::new(),
    };
    SendOutcome::Sent { answer: answer.encode() }
}

/// Waits until the child `pid` has ended, and leaves it unreaped: until it is reaped its number, which is its group's
/// too, is nobody else's.
fn wait_unreaped(pid: u32) {
    loop {
        #[allow(unsafe_code)]
        // SAFETY: `info` is a `siginfo_t` of this frame, which the call writes and nothing here reads.
        let waited = unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT)
        };
        let why = std::io::Error::last_os_error();
        if waited == 0 || why.kind() != std::io::ErrorKind::Interrupted {
            return;
        }
    }
}

/// Runs a program on this machine, as this file says; a program that is not the Owner's own runs confined so.
#[derive(Clone, Debug, Default)]
pub struct ProcessPort {
    pub confine: Confine,
    /// The seats' side of the door (the socket the host serves seats at): the fence of a seat's run carries it (row
    /// seat-sandbox-green-behind-fence).
    pub doors: Vec<std::path::PathBuf>,
    /// Who each key speaks for: a key folder is carried into a seat's run only for the person its key speaks for.
    pub speakers: Speakers,
    pub(super) native: Option<Arc<super::native_stop::Permit>>,
    /// What a native builder's runs may do ([`crate::native_serving`]); none: no run here is one.
    serving: Option<Arc<crate::native_serving::NativeServing>>,
    /// The program whose `sandbox-run` a fenced run goes through; none: this one.
    pub(super) program: Option<std::path::PathBuf>,
    /// Explicit opt-in override for `sandbox.unproven_fence.disclaim_responsibility` (default `false`).
    disclaim_override: bool,
    runs: Runs,
}

impl ProcessPort {
    /// The port of a vault in these folders: a seat's program reaches neither of them (nor those `hidden` adds);
    /// each path of `kept` (the seats' side of the door) stays reachable.
    pub fn of_vault(data: &str, keys: &str, hidden: &[String], kept: &[&str]) -> ProcessPort {
        let mut folders = vec![data.to_string(), keys.to_string()];
        folders.extend(hidden.iter().cloned());
        ProcessPort {
            confine: Confine::new(&folders, kept),
            doors: kept.iter().map(std::path::PathBuf::from).collect(),
            ..Self::default()
        }
    }

    /// This port, reading who each key speaks for in `speakers` (the host's own, [`crate::Host`] keeps it current).
    pub fn with_speakers(self, speakers: Speakers) -> ProcessPort {
        ProcessPort { speakers, ..self }
    }

    /// This port, a native builder's run bound to its own effect as `serving` admits it: told by the program that
    /// opens the host alone, never by a request.
    pub fn with_native(
        self,
        serving: Option<Arc<crate::native_serving::NativeServing>>,
    ) -> ProcessPort {
        ProcessPort { serving, ..self }
    }

    /// This port, its fenced runs going through the `sandbox-run` of `program` (none: this program's own).
    pub fn with_program(self, program: Option<std::path::PathBuf>) -> ProcessPort {
        ProcessPort { program, ..self }
    }

    /// This port, with explicit opt-in for `sandbox.unproven_fence.disclaim_responsibility` (default `false`).
    pub fn with_disclaim_responsibility(self, disclaim_override: bool) -> ProcessPort {
        ProcessPort { disclaim_override, ..self }
    }

    /// A stretch of the output of the run of an act as it stands, and how long the output is by now; none: that run is no
    /// kept job, or it does not run here now.
    fn output_of(&self, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        let asked = postcard::from_bytes::<(Id, u64, u64)>(request);
        let (act, from, most) = asked.map_err(|_| not_here("the request names no run's output"))?;
        let path = self.runs.kept().get(&act).and_then(|run| run.output.clone());
        let read = path.and_then(|path| {
            let (mut file, mut bytes) = (File::open(path).ok()?, Vec::new());
            file.seek(SeekFrom::Start(from)).ok()?;
            (&file).take(most.min(STRETCH)).read_to_end(&mut bytes).ok()?;
            Some((bytes, file.metadata().ok()?.len()))
        });
        Ok(postcard::to_allocvec(&read).expect("plain data"))
    }

    /// What this machine is, and what the inputs of a step hold now.
    fn digest_of(&self, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        let asked = postcard::from_bytes::<(String, Vec<String>)>(request);
        let (worktree, inputs) = asked.map_err(|_| not_here("the request names no inputs"))?;
        let hidden = self.confine.hidden_now();
        let read = super::step_inputs::digests(Path::new(&worktree), &inputs, &hidden);
        let read = read.map_err(not_here)?;
        let platform = vec![("os", std::env::consts::OS), ("arch", std::env::consts::ARCH)];
        Ok(postcard::to_allocvec(&(platform, read)).expect("plain data"))
    }

    /// Whether `sandbox.unproven_fence.disclaim_responsibility` is active for this port (`false` by default).
    pub(super) fn disclaim_responsibility(&self) -> bool {
        self.disclaim_override || self.speakers.disclaim_responsibility()
    }

    /// THE SEAT'S CARRIAGE (row seat-sandbox-green-behind-fence; q69, direction 4): the words the sandbox runner's
    /// `--carry` takes for every seat's run, a fixed set this program gives and never the seat's request: the git folder
    /// its worktree commits into (`git`), the seats' side of the door (`door:`), and the seat's own key folder
    /// (`key:`): a folder the run's environment names that opens as a key of its own (`key new` made it), is no
    /// folder of the vault's nor holds one (the data, the keys and each folder hidden from a seat), AND whose key
    /// speaks for `actor`, the person who asked the run (row carriage-carries-own-key-only): another seat's key
    /// folder named in the env, or a key bound to nobody, is not carried, and the fence keeps the run out of it.
    pub(super) fn carriage(&self, env: &[(String, String)], actor: &str) -> String {
        let hidden = self.confine.hidden_now();
        let doors = self.doors.iter().filter_map(|d| std::fs::canonicalize(d).ok()).map(|d| format!("door:{}", d.display()));
        let mut keys: Vec<String> = Vec::new();
        for (_, value) in env {
            let Ok(folder) = std::fs::canonicalize(value) else { continue };
            let theirs = hidden.iter().any(|h| folder.starts_with(h) || h.starts_with(&folder));
            let speaks = |key: crate::door::OwnKey| self.speakers.person_of(&key.public()).is_some_and(|person| !actor.is_empty() && person.to_hex() == actor);
            if folder.is_dir() && !theirs && crate::door::OwnKey::open(&folder).is_ok_and(speaks) {
                let word = format!("key:{}", folder.display());
                if !keys.contains(&word) && !word.contains(char::is_whitespace) {
                    keys.push(word);
                }
            }
        }
        std::iter::once("git".to_string()).chain(doors.filter(|d| !d.contains(char::is_whitespace))).chain(keys).collect::<Vec<_>>().join(" ")
    }
}

/// THE TOOLCHAIN A RUN IS GIVEN (row fence-runs-toolchain-and-seat-scratch, TEAM4-07): the pairs of a seat's run that
/// name an installed toolchain, and the parts of each the fence admits to read and run, never to write: rustup's
/// toolchains and its settings, cargo's programs and the sources it fetched. Never the rest of such a folder (a
/// credentials file, a configuration that may hold a token). `update-hashes` is read so that rustup finds it made.
const TOOLCHAINS: [(&str, &[&str]); 2] = [("RUSTUP_HOME", &["toolchains", "settings.toml", "update-hashes"]), ("CARGO_HOME", &["bin", "registry", "git"])];

/// Whether `path` (real) may be carried into a seat's run: it is not, nor holds, a folder hidden from a seat (the
/// vault's data and keys), the vaults' folder of the host's home, or the home folder as a whole, and it lies in no git
/// tree (another seat's worktree) beneath the home folder or elsewhere.
fn carriable(path: &Path, home: Option<&Path>, hidden: &[std::path::PathBuf]) -> bool {
    let vaults = home.map(|h| h.join(".local/share/oneiron"));
    let theirs = hidden.iter().chain(&vaults).any(|h| path.starts_with(h) || h.starts_with(path));
    let holds_home = home.is_some_and(|h| h.starts_with(path));
    let in_a_tree = path.ancestors().take_while(|a| Some(*a) != home).any(|a| a.join(".git").exists());
    !theirs && !holds_home && !in_a_tree && !path.to_string_lossy().contains(char::is_whitespace)
}

/// The parts of the installed toolchain a seat's run is given in its pairs ([`TOOLCHAINS`]), each real and carriable.
pub(super) fn toolchain(
    env: &[(String, String)],
    hidden: &[std::path::PathBuf],
) -> Vec<std::path::PathBuf> {
    let home = std::env::var_os("HOME").and_then(|h| std::fs::canonicalize(h).ok());
    let mut parts = Vec::new();
    for (name, value) in env {
        let Some((_, wanted)) = TOOLCHAINS.iter().find(|(n, _)| n == name) else { continue };
        let Ok(folder) = std::fs::canonicalize(value) else { continue };
        if !folder.is_dir() || !carriable(&folder, home.as_deref(), hidden) {
            continue;
        }
        for part in wanted.iter() {
            let Ok(real) = std::fs::canonicalize(folder.join(part)) else { continue };
            if real.starts_with(&folder) && carriable(&real, home.as_deref(), hidden) && !parts.contains(&real) {
                parts.push(real);
            }
        }
    }
    parts
}

/// The seat's own scratch its pairs name (`TMPDIR`, the last one): a folder beneath its worktree; none else.
pub(super) fn scratch_given(
    env: &[(String, String)],
    worktree: &Path,
) -> Option<std::path::PathBuf> {
    let worktree = std::fs::canonicalize(worktree).ok()?;
    let (_, value) = env.iter().rev().find(|(name, _)| name == "TMPDIR")?;
    std::fs::canonicalize(value).ok().filter(|s| s.is_dir() && s.starts_with(&worktree) && !s.to_string_lossy().contains(char::is_whitespace))
}

/// The watcher's line: it waits for the end of its input, then ends the process group `$1` (TERM, and KILL after).
pub(super) const WATCH: &str =
    r#"read line; kill -TERM -- "-$1" 2>/dev/null; sleep 5; kill -KILL -- "-$1" 2>/dev/null"#;

/// What one request asks for, in its body's JSON.
#[derive(Deserialize)]
pub(super) struct Asked {
    pub(super) worktree: String,
    pub(super) command: String,
    pub(super) env: Vec<(String, String)>,
    pub(super) keep: usize,
    #[serde(default)]
    pub(super) tree: bool,
    /// The Owner's own program, by his own hand: it runs as the host's user, unconfined.
    #[serde(default)]
    pub(super) owners: bool,
    /// Run behind the fence (a seat's `program.run`): the sandbox runner, not bwrap. Not said: as before.
    #[serde(default)]
    pub(super) fenced: bool,
    /// What the Owner admitted beyond the fence (row fence-carries-real-done-command): the Setting
    /// `program.run.admit` at the act's place, as the pack read it; empty: nothing.
    #[serde(default)]
    pub(super) admit: String,
    /// Who asked the run, as hex (the act's proved actor): a key folder is carried for this person's own key alone.
    #[serde(default)]
    pub(super) actor: String,
}

/// What a request says of kept jobs: that the run it asks for is one, whose output is read while it runs; or, in the
/// place of a run, the act of the run to stop.
#[derive(Default, Deserialize)]
#[serde(default)]
struct JobAsked {
    live: bool,
    stop: Option<Id>,
}

/// The commit the worktree stands at and whether its tracked files differ from it; none when it is no git tree.
fn tree_of(worktree: &str) -> Option<serde_json::Value> {
    let git = |args: &[&str]| Command::new("git").args(args).current_dir(worktree).stdin(Stdio::null()).stderr(Stdio::null()).output().ok().filter(|o| o.status.success());
    let commit = String::from_utf8(git(&["rev-parse", "--verify", "HEAD^{commit}"])?.stdout).ok()?.trim().to_string();
    let status = git(&["status", "--porcelain", "--untracked-files=no"])?;
    Some(serde_json::json!({ "commit": commit, "changed": !status.stdout.is_empty() }))
}

/// The last `keep` lines of the file at `path`; bytes that are no text are read as if they were text, with a
/// mark where they are not.
pub(super) fn last_lines(path: &Path, keep: usize) -> Vec<String> {
    let bytes = std::fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[lines.len().saturating_sub(keep)..].to_vec()
}

/// The answer of a run behind the fence, from the runner's one line of JSON: the command's exit and last lines with the
/// fence's name; or, when nothing ran, the refusal by its name (the fence not proved here), never a bare run.
pub(super) fn fenced_answer(
    out_path: &Path,
    err_path: &Path,
    runner_exit: Option<i32>,
    millis: u64,
    tree: Option<serde_json::Value>,
) -> serde_json::Value {
    let line = std::fs::read_to_string(out_path).unwrap_or_default();
    let receipt: Option<serde_json::Value> = line.lines().rev().find_map(|l| serde_json::from_str(l).ok());
    match receipt {
        Some(r) if r.get("refused").is_some() => serde_json::json!({
            "exit": null, "millis": millis, "out": [], "err": [format!("{}: {}", r["refused"].as_str().unwrap_or_default(), r["why"].as_str().unwrap_or_default())],
            "tree": tree, "refused": format!("{}: {}", r["refused"].as_str().unwrap_or_default(), r["why"].as_str().unwrap_or_default()),
        }),
        Some(r) => {
            let mut body = serde_json::json!({
                "exit": r["exit"].as_i64(),
                "millis": millis,
                "out": r["out"],
                "err": r["err"],
                "tree": tree,
                "fence": r["fence"],
                "admitted": r["admitted"],
                "carried": r["carried"],
            });
            if let Some(proved) = r.get("fence_proved") {
                body["fence_proved"] = proved.clone();
            }
            if let Some(badge) = r.get("fence_badge") {
                body["fence_badge"] = badge.clone();
            }
            if let Some(reason) = r.get("fence_reason") {
                body["fence_reason"] = reason.clone();
            }
            if let Some(tracking) = r.get("tracking") {
                body["tracking"] = tracking.clone();
            }
            body
        }
        None => {
            let why = last_lines(err_path, 1).pop().unwrap_or_else(|| format!("the sandbox runner exited {runner_exit:?} with no receipt"));
            let refused = format!("{}: the sandbox runner gave no receipt: {why}", crate::child::FENCE_NOT_PROVED);
            serde_json::json!({ "exit": null, "millis": millis, "out": [], "err": [why], "tree": tree, "refused": refused })
        }
    }
}

/// The run of a native builder's edit (`program.builder.run` of the pack `program`), which ends before its act does: the
/// request is the act's id and the same JSON body, and the answer the same JSON, of the same run. What [`Self::send`]
/// holds a run to, the builder's win first, holds here. What runs is the host's own fixed script and never a command of
/// the seat's, and the whole vault waits for it. So on Linux it is confined as a seat's landing program is
/// ([`Confine`]): the runner behind the fence copies this whole program some times over before a command starts.
///
/// A kept job's two questions of this machine are answered here too, by their names.
impl LocalPort for ProcessPort {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        match operation.as_str() {
            "program.process.output" => return self.output_of(request),
            "program.process.digest" => return self.digest_of(request),
            _ => {}
        }
        let not_run = not_here::<String>;
        let read = postcard::from_bytes::<(Id, Vec<u8>)>(request).ok();
        let read = read.and_then(|(act, run)| Some((act, serde_json::from_slice(&run).ok()?)));
        let (act, mut run): (Id, serde_json::Map<String, serde_json::Value>) =
            read.ok_or_else(|| not_run("the request is no act's run".into()))?;
        if cfg!(target_os = "linux") {
            run.insert("fenced".into(), false.into());
            // Behind the fence its home folder is an empty one.
            if let Some(env) = run.get_mut("env").and_then(|env| env.as_array_mut()) {
                env.push(serde_json::json!(["GIT_CONFIG_GLOBAL", "/dev/null"]));
            }
        }
        let payload = serde_json::to_vec(&run).expect("plain data");
        let wire = WireRequest {
            act,
            number: 0,
            destination: "@this-machine".into(),
            method: "POST".into(),
            path: "/program/run".into(),
            query: vec![],
            headers: vec![],
            header: None,
            payload,
            is_look_up: false,
            within_ms: None,
        };
        let wire = postcard::to_allocvec(&wire).expect("plain data");
        let answer = match self.send(act, &wire) {
            SendOutcome::Sent { answer } => FarAnswer::read(&answer),
            SendOutcome::Failed { why } => return Err(not_run(why)),
            SendOutcome::Unknown => None,
        };
        let answer = answer.ok_or_else(|| not_run("nobody can tell what the run came to".into()))?;
        Ok(answer.body)
    }
}

impl OutsidePort for ProcessPort {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        if let Some(permit) = &self.native {
            return permit.send(self, act, request);
        }
        let Some(wire) = WireRequest::read(request) else {
            return SendOutcome::Failed { why: "the port was handed no wire request".to_string() };
        };
        if wire.destination.is_empty() {
            return SendOutcome::Failed { why: "the request names no destination".to_string() };
        }
        let job: JobAsked = serde_json::from_slice(&wire.payload).unwrap_or_default();
        if let Some(stop) = job.stop {
            self.runs.stop(stop);
            return sent(&serde_json::json!({}));
        }
        let asked: Asked = match serde_json::from_slice(&wire.payload) {
            Ok(asked) => asked,
            Err(e) => return SendOutcome::Failed { why: format!("the request's body is no run: {e}") },
        };
        // A native builder's run is bound to this one effect, stopped with its win, and asked again while it runs.
        if let Some(serving) = &self.serving {
            use crate::native_serving::Admission;
            match serving.admit_run(&asked.actor) {
                Admission::Ordinary => {}
                Admission::Refused(why) => {
                    let why = why.to_string();
                    return SendOutcome::Failed { why };
                }
                Admission::Native(read) => {
                    let Some(until) = read() else {
                        let why = crate::native_serving::WIN_DOES_NOT_STAND.to_string();
                        return SendOutcome::Failed { why };
                    };
                    let port = ProcessPort {
                        serving: None,
                        ..self.clone()
                    };
                    // A stop ends it as the end of its win does.
                    let runs = self.runs.clone();
                    let stands = move || if runs.is_stopped(act) { None } else { read() };
                    let port = port.with_native_stop(act, request, until, stands);
                    let came = port.send(act, request);
                    if !self.runs.ended(act).stopped {
                        return came;
                    }
                    let none: [&str; 0] = [];
                    return sent(&serde_json::json!({
                        "exit": null, "millis": 0, "out": none, "err": none,
                    }));
                }
            }
        }
        if !Path::new(&asked.worktree).is_dir() {
            return SendOutcome::Failed { why: format!("the worktree {} is no folder", asked.worktree) };
        }
        let tree = if asked.tree { tree_of(&asked.worktree) } else { None };
        let stamp = act.to_hex();
        let out_path = std::env::temp_dir().join(format!("host-node-program-{stamp}.out"));
        let err_path = std::env::temp_dir().join(format!("host-node-program-{stamp}.err"));
        let (out_file, err_file) = match (File::create(&out_path), File::create(&err_path)) {
            (Ok(out), Ok(err)) => (out, err),
            (out, err) => {
                let _ = std::fs::remove_file(&out_path);
                let _ = std::fs::remove_file(&err_path);
                let e = out.err().or_else(|| err.err()).expect("one of the two files was not made");
                return SendOutcome::Failed { why: format!("a file for the program's output was not made: {e}") };
            }
        };
        let this = std::env::current_exe().ok();
        let this = self.program.clone().or(this);
        // a seat's run of a command: the sandbox runner behind the fence, in its worktree (row program-run-fenced); a
        // seat's landing program: bwrap, confined as `Confine` says; the Owner's own: `sh -c` as the host's user
        let fenced = asked.fenced && !asked.owners;
        // a seat's run is carried the toolchain it is given and its own scratch as its /tmp (row
        // fence-runs-toolchain-and-seat-scratch): the folder its pairs name beneath its worktree, else a fresh one of
        // this port's, removed when the run ends
        let mut fresh = None;
        let carried = if fenced {
            let mut words = self.carriage(&asked.env, &asked.actor);
            for tool in toolchain(&asked.env, &self.confine.hidden_now()) {
                words.push_str(&format!(" tool:{}", tool.display()));
            }
            let scratch = scratch_given(&asked.env, Path::new(&asked.worktree)).or_else(|| {
                let made = std::env::temp_dir().join(format!("host-node-scratch-{stamp}"));
                std::fs::DirBuilder::new().mode(0o700).create(&made).ok()?;
                fresh = Some(made.clone());
                std::fs::canonicalize(made).ok().filter(|s| !s.to_string_lossy().contains(char::is_whitespace))
            });
            if let Some(scratch) = scratch {
                words.push_str(&format!(" tmp:{}", scratch.display()));
            }
            words
        } else {
            String::new()
        };
        let removed = |fresh: &Option<std::path::PathBuf>| {
            if let Some(made) = fresh {
                let _ = std::fs::remove_dir_all(made);
            }
        };
        let mut host_death_wr = None;
        let mut command = match (&this, asked.owners, fenced) {
            (_, true, _) => {
                let mut command = Command::new("sh");
                command.args(["-c", &asked.command]);
                command.stdin(Stdio::null());
                command
            }
            (Some(this), false, true) => {
                let Ok((host_rd, host_wr)) = crate::sandbox_run::make_host_death_pipe() else {
                    let _ = std::fs::remove_file(&out_path);
                    let _ = std::fs::remove_file(&err_path);
                    removed(&fresh);
                    return SendOutcome::Failed {
                        why: "a host death-watch pipe was not made".to_string(),
                    };
                };
                host_death_wr = Some(host_wr);
                let mut command = Command::new(this);
                let pairs: Vec<String> = asked.env.iter().map(|(name, value)| format!("{name}={value}")).collect();
                command.args([
                    "sandbox-run",
                    "--sh",
                    "--host-fd",
                    "0",
                    "--keep",
                    &asked.keep.to_string(),
                    "--carry",
                    &carried,
                ]);
                if self.disclaim_responsibility() {
                    command.arg("--disclaim-responsibility");
                }
                if !asked.admit.trim().is_empty() {
                    command.args(["--admit", asked.admit.trim()]);
                }
                if job.live {
                    command.arg("--live");
                }
                command.args([&asked.worktree, &asked.command]).args(&pairs);
                command.stdin(Stdio::from(host_rd));
                command
            }
            (None, false, true) => {
                let _ = std::fs::remove_file(&out_path);
                let _ = std::fs::remove_file(&err_path);
                removed(&fresh);
                return SendOutcome::Failed { why: "this program's own path was not read: a seat's run goes through its sandbox runner".to_string() };
            }
            (_, false, false) => {
                let mut command = Command::new(BWRAP);
                command.args(self.confine.args("sh", &["-c", &asked.command], Some(Path::new(&asked.worktree))));
                command.stdin(Stdio::null());
                command
            }
        };
        command.current_dir(&asked.worktree).stdout(out_file).stderr(err_file);
        if !fenced {
            for (name, value) in &asked.env {
                command.env(name, value);
            }
            if let Some(this) = &this {
                command.env("ONEIRON_PROGRAM", this);
            }
        }
        // The program leads a process group of its own, so that the whole of it can be ended at once.
        command.process_group(0);
        let started = Instant::now();
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => {
                let _ = std::fs::remove_file(&out_path);
                let _ = std::fs::remove_file(&err_path);
                removed(&fresh);
                let how = if asked.owners { String::new() } else { format!(" (a seat's program is started confined by {}; is it on this machine?)", BWRAP) };
                return SendOutcome::Failed { why: format!("the program was not started: {e}{how}") };
            }
        };
        // A program does not outlive its host: a watcher reads a pipe only this host holds the other end of. When the
        // host is gone, however it went, the read ends and the watcher ends the program's whole group.
        // A stop closes that pipe itself.
        let mut watcher = Command::new("sh")
            .arg("-c")
            .arg(WATCH)
            .arg("sh")
            .arg(child.id().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
        // The runner copies what a kept job prints to its own error output.
        let live = job.live.then(|| if fenced { err_path.clone() } else { out_path.clone() });
        self.runs.started(act, watcher.as_mut().ok().and_then(|w| w.stdin.take()), live);
        wait_unreaped(child.id());
        let ended = self.runs.ended(act);
        if ended.stopped {
            // The program has ended and may have left others of its group behind: a stopped run ends whole.
            super::native_stop::signal_group(child.id(), libc::SIGKILL);
        }
        let status = child.wait();
        drop(host_death_wr);
        removed(&fresh);
        let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        if let Ok(mut watcher) = watcher {
            // Its whole group: it may be in its wait before the KILL.
            super::native_stop::signal_group(watcher.id(), libc::SIGKILL);
            let _ = watcher.wait();
        }
        let status = match status {
            Ok(status) => status,
            Err(_) => {
                let _ = std::fs::remove_file(&out_path);
                let _ = std::fs::remove_file(&err_path);
                return SendOutcome::Unknown;
            }
        };
        let body = if ended.stopped {
            // However the program took the signal, it did not end by itself: it has no exit code.
            let out = if !fenced {
                last_lines(&out_path, asked.keep)
            } else if job.live {
                last_lines(&err_path, asked.keep)
            } else {
                Vec::new()
            };
            serde_json::json!({
                "exit": null,
                "millis": millis,
                "out": out,
                "err": if fenced { Vec::new() } else { last_lines(&err_path, asked.keep) },
                "tree": tree,
                "fence": fenced.then_some(crate::sandbox_run::RUN_FENCE.as_str()),
            })
        } else if fenced {
            // A kept job's own words are no reason why its runner gave no receipt.
            let why = if job.live { Path::new("") } else { err_path.as_path() };
            fenced_answer(&out_path, why, status.code(), millis, tree)
        } else {
            serde_json::json!({
                "exit": status.code(),
                "millis": millis,
                "out": last_lines(&out_path, asked.keep),
                "err": last_lines(&err_path, asked.keep),
                "tree": tree,
            })
        };
        let _ = std::fs::remove_file(&out_path);
        let _ = std::fs::remove_file(&err_path);
        sent(&body)
    }

    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        // A program started by a host that has since stopped is gone with it, and nobody saw its end.
        LookUp::CannotTell
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use serde_json::{Value, json};

    fn act() -> Id {
        Id::of(Purpose::new("test.program.act"), &[b"one act".as_slice()])
    }

    fn wire(payload: Value) -> Vec<u8> {
        let wire = WireRequest {
            act: act(),
            number: 0,
            destination: "@this-machine".into(),
            method: "POST".into(),
            path: "/program/run".into(),
            query: Vec::new(),
            headers: Vec::new(),
            header: None,
            payload: payload.to_string().into_bytes(),
            is_look_up: false,
            within_ms: None,
        };
        postcard::to_allocvec(&wire).expect("a wire request encodes: plain data")
    }

    #[test]
    fn a_run_answers_with_its_exit_and_its_last_lines_and_a_missing_worktree_fails() {
        let dir = tempfile::tempdir().expect("a folder for the run");
        let worktree = dir.path().to_string_lossy().into_owned();
        let request = wire(json!({
            "worktree": worktree,
            "command": r#"printf 'a\nb\n'; echo "$M2_RUN_WORD" 1>&2; exit 3"#,
            "env": [["M2_RUN_WORD", "walnut"]],
            "keep": 20,
        }));
        let SendOutcome::Sent { answer } = ProcessPort::default().send(act(), &request) else { panic!("the run is sent") };
        let answer = FarAnswer::read(&answer).expect("the answer reads");
        assert_eq!(answer.status, 200);
        let body: Value = serde_json::from_slice(&answer.body).expect("the answer's body is JSON");
        assert_eq!(body["exit"], json!(3));
        assert!(body["millis"].is_u64(), "{body}");
        assert_eq!(body["out"], json!(["a", "b"]));
        assert_eq!(body["err"], json!(["walnut"]));

        let missing = dir.path().join("missing").to_string_lossy().into_owned();
        let request = wire(json!({ "worktree": missing, "command": "true", "env": [], "keep": 20 }));
        assert!(matches!(ProcessPort::default().send(act(), &request), SendOutcome::Failed { .. }), "no folder, no run");
        assert!(matches!(ProcessPort::default().look_up(act(), &request), LookUp::CannotTell));
        assert_eq!(body["tree"], Value::Null, "no tree was asked for");
    }

    /// Row carriage-carries-own-key-only: a key folder named in a seat's env is carried only when its key speaks for
    /// the person who asked the run; another person's, a key that speaks for nobody, and a run with no actor carry none.
    #[test]
    fn the_carriage_carries_a_key_folder_only_for_the_person_its_key_speaks_for() {
        let dir = tempfile::tempdir().expect("a folder for two keys");
        let (own, other, nobody) = (dir.path().join("own"), dir.path().join("other"), dir.path().join("nobody"));
        let key = |at: &Path| crate::door::OwnKey::make(at).expect("a key is made").public();
        let (own_key, other_key) = (key(&own), key(&other));
        key(&nobody);
        let (me, them) = (core_people::PersonId::of(&[b"me".as_slice()]), core_people::PersonId::of(&[b"them".as_slice()]));
        let port = ProcessPort::default();
        port.speakers.set(1, [(own_key, me), (other_key, them)]);
        assert!(!port.speakers.stale_at(1) && port.speakers.stale_at(2), "what is kept is read at one commit");
        let env: Vec<(String, String)> = [("OWN_KEY", &own), ("SEAT_KEY", &other), ("NOBODY_KEY", &nobody)].iter().map(|(n, at)| (n.to_string(), at.to_string_lossy().into_owned())).collect();
        let word = |at: &Path| format!("key:{}", std::fs::canonicalize(at).expect("the folder is there").display());
        let mine = port.carriage(&env, &me.id().to_hex());
        assert!(mine.split(' ').any(|w| w == word(&own)), "the asker's own key folder is carried: {mine}");
        assert!(!mine.contains(&word(&other)) && !mine.contains(&word(&nobody)), "no other key folder is carried: {mine}");
        let theirs = port.carriage(&env, &them.id().to_hex());
        assert!(theirs.split(' ').any(|w| w == word(&other)) && !theirs.contains(&word(&own)), "each person is carried their own: {theirs}");
        assert_eq!(port.carriage(&env, ""), "git", "a run that names no actor is carried no key folder");
        assert_eq!(ProcessPort::default().carriage(&env, &me.id().to_hex()), "git", "a key that speaks for nobody is not carried");
    }

    /// Row fence-runs-toolchain-and-seat-scratch: a seat's run is carried the parts of the toolchain its pairs name, read
    /// alone, never a credentials file, a folder hidden from a seat or one in a git tree; its scratch is a folder
    /// beneath its worktree alone; and a failed command's first refused access is found in its error output.
    #[test]
    fn a_seat_run_is_carried_its_toolchain_parts_and_its_own_scratch_alone() {
        let dir = tempfile::tempdir().expect("a folder for a toolchain");
        let real = std::fs::canonicalize(dir.path()).expect("the folder is there");
        let (rustup, cargo, wt) = (real.join("rustup"), real.join("cargo"), real.join("wt"));
        for folder in [rustup.join("toolchains/stable/bin"), cargo.join("bin"), cargo.join("registry"), wt.join(".scratch/tmp")] {
            std::fs::create_dir_all(folder).expect("a folder");
        }
        std::fs::write(rustup.join("settings.toml"), "").expect("a file");
        std::fs::write(cargo.join("credentials.toml"), "token").expect("a file");
        let pair = |name: &str, at: &Path| (name.to_string(), at.to_string_lossy().into_owned());
        let env = vec![pair("RUSTUP_HOME", &rustup), pair("CARGO_HOME", &cargo), pair("TMPDIR", &wt.join(".scratch/tmp"))];
        let given = toolchain(&env, &[]);
        assert_eq!(given, vec![rustup.join("toolchains"), rustup.join("settings.toml"), cargo.join("bin"), cargo.join("registry")]);
        assert!(!given.iter().any(|p| p.ends_with("credentials.toml")), "no credentials file is carried");
        assert_eq!(toolchain(&env, &[cargo.clone()]), vec![rustup.join("toolchains"), rustup.join("settings.toml")], "a hidden folder is not carried");
        assert_eq!(scratch_given(&env, &wt), Some(wt.join(".scratch/tmp")), "the scratch beneath the worktree is the run's");
        assert_eq!(scratch_given(&[pair("TMPDIR", &cargo)], &wt), None, "a scratch outside the worktree is not");
        std::fs::create_dir(real.join(".git")).expect("a git folder");
        assert!(toolchain(&env, &[]).is_empty(), "a toolchain in a git tree (another seat's worktree) is not carried");
        let err = b"bash: /a.make: Permission denied\nrm: cannot remove '': Function not implemented\n";
        assert_eq!(crate::sandbox_run::first_refused(err).as_deref(), Some("bash: /a.make: Permission denied"));
        assert_eq!(crate::sandbox_run::first_refused(b"error: no such file\n"), None);
    }

    #[test]
    fn a_run_asked_for_its_tree_answers_the_commit_it_started_on_and_whether_it_was_changed() {
        let dir = tempfile::tempdir().expect("a folder for the run");
        let git = |args: &[&str]| assert!(Command::new("git").args(args).current_dir(dir.path()).output().expect("git runs").status.success(), "git {args:?}");
        git(&["init", "-q"]);
        std::fs::write(dir.path().join("a"), "one\n").expect("a file");
        git(&["add", "a"]);
        git(&["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "one"]);
        let head = String::from_utf8(Command::new("git").args(["rev-parse", "HEAD"]).current_dir(dir.path()).output().expect("git runs").stdout).expect("text");
        let worktree = dir.path().to_string_lossy().into_owned();
        let body = |command: &str| {
            let request = wire(json!({ "worktree": worktree, "command": command, "env": [], "keep": 20, "tree": true }));
            let SendOutcome::Sent { answer } = ProcessPort::default().send(act(), &request) else { panic!("the run is sent") };
            serde_json::from_slice::<Value>(&FarAnswer::read(&answer).expect("the answer reads").body).expect("JSON")
        };
        // the tree is read before the program starts: a program that changes a tracked file does not change it
        assert_eq!(body("echo two > a")["tree"], json!({ "commit": head.trim(), "changed": false }));
        assert_eq!(body("true")["tree"], json!({ "commit": head.trim(), "changed": true }));
    }
}
