//! The port that runs one program on this machine for the pack `program` (its port `program.process`): one
//! `sh -c` line, in the worktree the request names, with this host's own environment and the pairs the request
//! adds. It waits until the program ends, so the host program hands it in wrapped (`super::Beside`): its send runs
//! on a thread beside the host's loop, and the door answers while the program runs. It has no deadline and no cap.
//! A program that is not the Owner's own (a seat's: `"owners"` false, as the pack `program` asks it) runs BEHIND THE
//! FENCE (row program-run-fenced): this program's sandbox runner (`sandbox-run --sh`, [`crate::sandbox_run`]) runs the
//! line behind `host.fence.linux_landlock_run` with the worktree as the run's folder: it reads the system's folders
//! and the worktree, writes the worktree alone, makes no socket and sees no process of the host; its environment is
//! the request's pairs and the admitted compile/test token counts. Bubblewrap ([`super::Confine`], row seat-sandbox) is not around it: the fence reaches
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
//! be read by stretches during and after the run (the local operation `program.process.output`); `{"stop":"<act>"}`, in the place
//! of a run, ends the run of that act, its whole group of processes with it, and its answer's `exit` is then null with
//! no `refused`; the local operation `program.process.digest` reads the inputs of a step (`super::step_inputs`).
//!
//! A RUN OF CLIPPY (row p0-clippy-toml-and-message-format-cache-isolation): the pack names the target folder of what a
//! run selects and says so in the request's `placement`; by what configuration it lints a pack cannot read. This port
//! reads it (`clippy_config`) and goes one folder below the pack's: `c-<key>`, for the runs that lint by the same one;
//! or `clean-<stamp>`, which no run had before, when the placement asks for a clean folder or the configuration is not
//! read. `program.process.digest` says the same key beside the machine's own stamps, as `clippy_config_key`.

use super::job_journal::{LocalSlot, RecoveryStep};
use super::local_scope::measure::Footprint;
use crate::pool::booking::{Compile, Policy, QUEUED, Recovery, StartKind, WEDGED};
use std::time::Duration;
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
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::time::Instant;

#[path = "clippy_config.rs"]
mod clippy_config;
use clippy_config::clippy_config_fingerprint;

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

/// How many bytes of a job's output one read hands out at most.
const STRETCH: u64 = 64 << 10;
const MAX_KEPT_LOG_BYTES: u64 = 64 << 20;

/// The directory itself indexes logs by act. Vault logs need no in-memory index
/// to rebuild on restart; a port without a vault owns its private directory.
#[derive(Debug, Default)]
struct KeptLogs {
    vault: Option<PathBuf>,
    temporary: OnceLock<std::io::Result<PathBuf>>,
}

impl KeptLogs {
    fn path(&self, act: Id) -> Option<PathBuf> {
        let dir = self
            .vault
            .as_ref()
            .or_else(|| self.temporary.get()?.as_ref().ok())?;
        Some(dir.join(format!("{}.log", act.to_hex())))
    }

    fn keep(&self, act: Id, stamp: &str, log: &Path, errors: Option<&Path>) -> std::io::Result<()> {
        let dir = if let Some(dir) = &self.vault {
            std::fs::DirBuilder::new()
                .mode(0o700)
                .recursive(true)
                .create(dir)?;
            dir
        } else {
            self.temporary
                .get_or_init(|| {
                    let dir = std::env::temp_dir().join(format!("host-node-program-logs-{stamp}"));
                    std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
                    Ok(dir)
                })
                .as_ref()
                .map_err(|e| std::io::Error::from(e.kind()))?
        };
        // The vault can be on another filesystem. Publish only a completed copy.
        let pending = dir.join(format!("{stamp}.tmp"));
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&pending)?;
        let mut publish = || {
            let mut source = File::open(log)?.take(MAX_KEPT_LOG_BYTES);
            let n = std::io::copy(&mut source, &mut file)?;
            if let Some(path) = errors {
                let mut rest = File::open(path)?.take(MAX_KEPT_LOG_BYTES - n);
                std::io::copy(&mut rest, &mut file)?;
            }
            std::fs::rename(&pending, self.path(act).expect("log directory"))
        };
        let result = publish();
        if result.is_err() {
            let _ = std::fs::remove_file(pending);
        }
        result
    }
}

impl Drop for KeptLogs {
    fn drop(&mut self) {
        if let Some(Ok(dir)) = self.temporary.get() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn platform_with_tools(
    rustc: Option<&str>,
    cargo: Option<&str>,
    cargo_blink: Option<&str>,
) -> Vec<(String, String)> {
    [
        ("os", std::env::consts::OS),
        ("arch", std::env::consts::ARCH),
        ("rustc", rustc.unwrap_or("absent")),
        ("cargo", cargo.unwrap_or("absent")),
        ("cargo_blink", cargo_blink.unwrap_or("absent")),
    ]
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .into()
}

/// A missing or unresponsive tool must not block digest reads. Don't wait for EOF:
/// another process started by a wrapper could still have its stdout open.
fn tool_version(tool: &Path) -> Option<String> {
    let mut child = Command::new(tool)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if started.elapsed() < Duration::from_secs(1) => {
                std::thread::sleep(Duration::from_millis(5));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut stdout = child.stdout?;
    rustix::fs::fcntl_setfl(&stdout, rustix::fs::OFlags::NONBLOCK).ok()?;
    let mut buffer = [0; 4096];
    let n = stdout.read(&mut buffer).ok()?;
    let version = std::str::from_utf8(&buffer[..n])
        .ok()?
        .lines()
        .next()?
        .trim();
    (!version.is_empty()).then(|| version.to_owned())
}

fn host_platform() -> Vec<(String, String)> {
    let blink = tool_version(Path::new("cargo-blink")).or_else(|| {
        [("CARGO_HOME", "bin"), ("HOME", ".local/bin")]
            .into_iter()
            .find_map(|(base, bin)| {
                let dir = PathBuf::from(std::env::var_os(base)?);
                tool_version(&dir.join(bin).join("cargo-blink"))
            })
    });
    platform_with_tools(
        tool_version(Path::new("rustc")).as_deref(),
        tool_version(Path::new("cargo")).as_deref(),
        blink.as_deref(),
    )
}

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
        let mut info = std::mem::MaybeUninit::<libc::siginfo_t>::zeroed();
        #[allow(unsafe_code)]
        // SAFETY: waitid gets a writable siginfo_t for this call. We never read its contents.
        let waited = unsafe {
            libc::waitid(libc::P_PID, pid as libc::id_t, info.as_mut_ptr(), libc::WEXITED | libc::WNOWAIT)
        };
        let why = std::io::Error::last_os_error();
        if waited == 0 || why.kind() != std::io::ErrorKind::Interrupted {
            return;
        }
    }
}


pub(super) fn group_empty(group: u32) -> bool {
    let Ok(pid) = i32::try_from(group) else {
        return false;
    };
    if pid <= 1 {
        return false;
    }
    #[allow(unsafe_code)]
    // SAFETY: signal 0 probes the group only. EPERM or any uncertainty keeps it booked.
    let result = unsafe { libc::kill(-pid, 0) };
    if result == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH) {
        return false;
    }
    // A native supervisor may not itself be a group leader.
    #[allow(unsafe_code)]
    // SAFETY: the same existence probe, for the positive supervisor pid.
    let owner = unsafe { libc::kill(pid, 0) };
    owner < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

impl Compile {
    pub(crate) fn test_width(args: &[String]) -> u32 {
        jobserver_width(&args.join(" "))
    }

    /// Admission reserves the larger width, but each consumer keeps its own
    /// (last explicit) limit. An absent variable uses the admitted width.
    pub(crate) fn widths<'a>(
        &self,
        env: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> [(&'static str, String); 2] {
        let tokens = self.need.tokens;
        let mut limits = [("CARGO_BUILD_JOBS", tokens), ("RUST_TEST_THREADS", tokens)];
        for (name, value) in env {
            if let Some((_, limit)) = limits.iter_mut().find(|(key, _)| *key == name) {
                *limit = value.parse::<u32>().unwrap_or(tokens).min(tokens);
            }
        }
        limits.map(|(name, width)| (name, width.to_string()))
    }

    fn command_env(&self, command: &mut Command, pairs: &[(String, String)]) {
        command.envs(pairs.iter().map(|(k, v)| (k, v)));
        command.envs(self.widths(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str()))));
    }

    fn for_pack(asked: &Asked) -> Result<Self, Refusal> {
        Self::local(
            StartKind::Pack,
            &asked.command,
            asked.env.iter().map(|(k, v)| (k.as_str(), v.as_str())),
        )
    }

    pub(crate) fn local<'a>(
        kind: StartKind,
        line: &str,
        env: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Result<Self, Refusal> {
        let mut nonce = [0u8; 32];
        getrandom::getrandom(&mut nonce).map_err(|_| Refusal::new(QUEUED, "no job generation"))?;
        let mut tokens = jobserver_width(line);
        let mut ram = 0;
        let mut disk = 0;
        for (name, value) in env {
            let amount = || {
                value
                    .parse()
                    .map_err(|_| Refusal::new(QUEUED, format!("invalid {name}")))
            };
            match name {
                "CARGO_BUILD_JOBS" | "RUST_TEST_THREADS" => {
                    let requested =
                        value
                            .parse::<u32>()
                            .ok()
                            .filter(|n| *n != 0)
                            .ok_or_else(|| {
                                Refusal::new(QUEUED, format!("unknown jobserver width: {name}"))
                            })?;
                    tokens = tokens.max(requested);
                }
                "MAKEFLAGS" | "CARGO_MAKEFLAGS" => tokens = tokens.max(jobserver_width(value)),
                "ONEIRON_BUILD_RAM_BYTES" => ram = amount()?,
                "ONEIRON_BUILD_DISK_BYTES" => disk = amount()?,
                _ => {}
            }
        }
        Ok(Self {
            order: Id::of(core_base::Purpose::new("host.compile.unit"), &[&nonce]),
            kind,
            need: Footprint { tokens, ram, disk },
            requires: Vec::new(),
            affinity: None,
        })
    }
}

fn jobserver_width(line: &str) -> u32 {
    let mut words = line.split_ascii_whitespace();
    let mut width = 1;
    while let Some(word) = words.next() {
        let count = match word {
            "-j" | "--jobs" | "--test-threads" => words.next(),
            _ => word
                .strip_prefix("-j")
                .or_else(|| word.strip_prefix("--jobs="))
                .or_else(|| word.strip_prefix("--test-threads=")),
        };
        if let Some(n) = count.and_then(|s| s.trim_end_matches([';', '&']).parse::<u32>().ok()) {
            width = width.max(n);
        }
    }
    width
}

/// Cumulative counters for a *tree*, not elapsed time in the command. A
/// worker appearing, leaving, unblocking, or exchanging a jobserver token
/// changes the sample. Incomplete observations break the proof of a wedge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, Deserialize)]
pub(crate) struct Progress {
    pub cpu_ticks: u64,
    pub io_bytes: u64,
    pub jobserver_ops: u64,
    pub workers: u64,
    pub blocked: u64,
}

#[cfg(target_os = "linux")]
fn blocked_threads(dir: &Path, pending: &mut Vec<u32>, total: &mut Progress) -> Option<bool> {
    let mut all_blocked = true;
    let mut count = 0;
    let mut expected = None;
    for task in std::fs::read_dir(dir.join("task")).ok()? {
        let path = task.ok()?.path();
        let stat = std::fs::read_to_string(path.join("stat")).ok()?;
        let channel = std::fs::read_to_string(path.join("wchan")).ok()?;
        let tid: u64 = stat.split_ascii_whitespace().next()?.parse().ok()?;
        let fields: Vec<_> = stat.rsplit_once(") ")?.1.split_ascii_whitespace().collect();
        let number = |i: usize| fields.get(i)?.parse::<u64>().ok();
        let threads = number(17)?;
        if expected.replace(threads).is_some_and(|n| n != threads) {
            return None;
        }
        count += 1;
        total.cpu_ticks = total
            .cpu_ticks
            .checked_add(number(11)?)?
            .checked_add(number(12)?)?;
        total.workers = total.workers.wrapping_add(number(19)? ^ tid);
        let state = *fields.first()?;
        let waiting = state == "S"
            && ["futex", "pipe_read", "pipe_write", "do_wait"]
                .iter()
                .any(|w| channel.contains(w));
        if matches!(state, "T" | "t" | "D") || waiting {
            total.blocked += 1;
        } else {
            all_blocked = false;
        }
        let children = std::fs::read_to_string(path.join("children")).ok()?;
        for child in children.split_ascii_whitespace() {
            pending.push(child.parse().ok()?);
        }
    }
    (count == expected?).then_some(all_blocked)
}

#[cfg(target_os = "linux")]
fn tree_progress(root: u32) -> Option<Progress> {
    let mut pending = vec![root];
    let mut seen = std::collections::BTreeSet::new();
    let mut total = Progress::default();
    let mut all_blocked = true;
    while let Some(pid) = pending.pop() {
        if !seen.insert(pid) {
            continue;
        }
        let dir = PathBuf::from(format!("/proc/{pid}"));
        let io = std::fs::read_to_string(dir.join("io")).ok()?;
        let count = |key: &str| {
            io.lines()
                .find_map(|s| s.strip_prefix(key))?
                .trim()
                .parse::<u64>()
                .ok()
        };
        total.io_bytes = total
            .io_bytes
            .checked_add(count("rchar:")?)?
            .checked_add(count("wchar:")?)?;
        // Include pipe read/write completions (even a zero-byte wake) as well
        // as bytes; jobserver tokens need not touch a disk or stdout.
        total.jobserver_ops = total
            .jobserver_ops
            .checked_add(count("syscr:")?)?
            .checked_add(count("syscw:")?)?;
        all_blocked &= blocked_threads(&dir, &mut pending, &mut total)?;
    }
    if !all_blocked {
        total.blocked = 0;
    }
    Some(total)
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy)]
struct ProcessProgressSample {
    progress: Progress,
    expected_threads: u64,
    // Includes ordinary waits: only a proved block can contribute to a wedge.
    runnable: u64,
}

#[cfg(target_os = "macos")]
use libc as mach;

#[cfg(all(test, not(target_os = "macos")))]
mod mach {
    // <mach/thread_info.h> run states are absent from libc on the Linux test host.
    pub const TH_STATE_RUNNING: i32 = 1;
    pub const TH_STATE_STOPPED: i32 = 2;
    pub const TH_STATE_WAITING: i32 = 3;
}

#[cfg(any(target_os = "macos", test))]
impl ProcessProgressSample {
    fn count_macos_thread(&mut self, state: i32) -> Option<()> {
        match state {
            mach::TH_STATE_STOPPED => self.progress.blocked += 1,
            mach::TH_STATE_RUNNING | mach::TH_STATE_WAITING => self.runnable += 1,
            _ => return None,
        }
        Some(())
    }
}

#[cfg(any(target_os = "macos", test))]
fn fold_tree_progress(samples: &[ProcessProgressSample]) -> Option<Progress> {
    if samples.is_empty() {
        return None;
    }
    let mut total = Progress::default();
    let mut all_blocked = true;
    for sample in samples {
        let p = sample.progress;
        if sample.expected_threads == 0
            || p.blocked.checked_add(sample.runnable)? != sample.expected_threads
        {
            return None;
        }
        total.cpu_ticks = total.cpu_ticks.checked_add(p.cpu_ticks)?;
        total.io_bytes = total.io_bytes.checked_add(p.io_bytes)?;
        total.jobserver_ops = total.jobserver_ops.checked_add(p.jobserver_ops)?;
        total.workers = total.workers.checked_add(p.workers)?;
        total.blocked = total.blocked.checked_add(p.blocked)?;
        all_blocked &= sample.runnable == 0;
    }
    if !all_blocked {
        total.blocked = 0;
    }
    Some(total)
}

#[cfg(target_os = "macos")]
fn macos_threads(pid: i32, count: i32) -> Option<Vec<u64>> {
    // sys/proc_info.h: PROC_PIDLISTTHREADS returns handles for PROC_PIDTHREADINFO.
    const PROC_PIDLISTTHREADS: i32 = 6;
    // Leave one extra slot so a growing list cannot look complete by filling the buffer.
    let width = size_of::<u64>() as i32;
    let capacity = count.checked_add(1)?;
    let bytes = capacity.checked_mul(width)?;
    let mut ids = vec![0u64; usize::try_from(capacity).ok()?];
    #[allow(unsafe_code)]
    // SAFETY: ids has room for `bytes` bytes of aligned thread handles.
    let n =
        unsafe { libc::proc_pidinfo(pid, PROC_PIDLISTTHREADS, 0, ids.as_mut_ptr().cast(), bytes) };
    if n <= 0 || n != bytes - width {
        return None;
    }
    ids.truncate(count as usize);
    ids.sort_unstable();
    if ids.windows(2).any(|pair| pair[0] == pair[1]) {
        return None;
    }
    Some(ids)
}

#[cfg(target_os = "macos")]
fn macos_process_sample(pid: i32) -> Option<ProcessProgressSample> {
    #[allow(unsafe_code)]
    // SAFETY: both structures contain only integer fields. Each call receives the
    // matching flavor and writable storage; accept only a full, successful read.
    let (task, usage) = unsafe {
        let mut task: libc::proc_taskinfo = std::mem::zeroed();
        let size = size_of::<libc::proc_taskinfo>() as i32;
        if libc::proc_pidinfo(pid, libc::PROC_PIDTASKINFO, 0, (&raw mut task).cast(), size) != size
        {
            return None;
        }
        let mut usage: libc::rusage_info_v2 = std::mem::zeroed();
        if libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&raw mut usage).cast()) != 0 {
            return None;
        }
        (task, usage)
    };
    let progress = Progress {
        cpu_ticks: task.pti_total_user.checked_add(task.pti_total_system)?,
        io_bytes: usage
            .ri_diskio_bytesread
            .checked_add(usage.ri_diskio_byteswritten)?,
        // Darwin counts all Unix calls, including pipe operations that never reach disk.
        jobserver_ops: u64::try_from(task.pti_syscalls_unix).ok()?,
        // As on Linux, track worker identity, not just the number still present.
        workers: usage.ri_proc_start_abstime ^ pid as u64,
        blocked: 0,
    };
    let mut sample = ProcessProgressSample {
        progress,
        expected_threads: u64::try_from(task.pti_threadnum).ok()?,
        runnable: 0,
    };
    for tid in macos_threads(pid, task.pti_threadnum)? {
        #[allow(unsafe_code)]
        // SAFETY: all fields of proc_threadinfo are integers or arrays of integers.
        let mut thread: libc::proc_threadinfo = unsafe { std::mem::zeroed() };
        let size = size_of::<libc::proc_threadinfo>() as i32;
        #[allow(unsafe_code)]
        // SAFETY: thread is writable for size bytes; only a full read is used.
        let n = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTHREADINFO,
                tid,
                (&raw mut thread).cast(),
                size,
            )
        };
        if n != size {
            return None;
        }
        sample.progress.workers = sample.progress.workers.checked_add(tid)?;
        sample.count_macos_thread(thread.pth_run_state)?;
    }
    Some(sample)
}

#[cfg(target_os = "macos")]
fn tree_progress(root: u32) -> Option<Progress> {
    let mut pending = vec![i32::try_from(root).ok()?];
    let mut seen = std::collections::BTreeSet::new();
    let mut samples = Vec::new();
    let mut children = vec![0i32; 64];
    while let Some(pid) = pending.pop() {
        if pid <= 0 || !seen.insert(pid) {
            return None;
        }
        samples.push(macos_process_sample(pid)?);
        loop {
            let bytes = i32::try_from(std::mem::size_of_val(children.as_slice())).ok()?;
            #[allow(unsafe_code)]
            // SAFETY: __error points to this thread's errno and children is writable
            // for `bytes` bytes. libproc returns a PID count, possibly zero even on error.
            let n = unsafe {
                *libc::__error() = 0;
                let n = libc::proc_listchildpids(pid, children.as_mut_ptr().cast(), bytes);
                if n == 0 && *libc::__error() != 0 {
                    return None;
                }
                usize::try_from(n).ok()?
            };
            if n < children.len() {
                pending.extend_from_slice(&children[..n]);
                break;
            }
            // A full buffer might have omitted a child. Retry before trusting it.
            children.resize(children.len().checked_mul(2)?, 0);
        }
    }
    fold_tree_progress(&samples)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn tree_progress(_: u32) -> Option<Progress> {
    // No complete tree I/O observation: do not diagnose by time alone.
    None
}

#[derive(Default)]
pub(crate) struct Stall {
    baseline: Option<(u64, Progress)>,
    reported: bool,
}

impl Stall {
    pub(crate) fn observe(
        &mut self,
        now: u64,
        sample: Option<Progress>,
        limits: Policy,
    ) -> Option<Recovery> {
        let Some(sample) = sample.filter(|s| s.blocked > 0) else {
            *self = Self::default();
            return None;
        };
        if let Some((since, old)) = self.baseline
            && old == sample
            && now >= since
        {
            if !self.reported && now - since >= limits.zero_ms {
                self.reported = true;
                return Some(limits.recovery);
            }
        } else {
            self.baseline = Some((now, sample));
            self.reported = false;
        }
        None
    }
}

pub(crate) struct RecoveryReport {
    pub terminated: bool,
    pub message: String,
}

/// Publish a self-contained worktree snapshot in the host-private journal.
/// Do not follow links, copy git's own database, or archive the rescue itself.
fn checkpoint_worktree(run: &Path, hidden: &[PathBuf], archive: &Path) -> std::io::Result<()> {
    use std::fs;
    use std::io::Error;

    let root = run.canonicalize()?;
    let journal = archive.parent().expect("journal rescue path");
    if hidden
        .iter()
        .map(PathBuf::as_path)
        .chain([journal])
        .any(|path| root.starts_with(path) || path.starts_with(&root))
    {
        return Err(Error::other("worktree overlaps private storage"));
    }
    let partial = archive.with_extension("partial");
    let file = File::create_new(&partial)?;
    let publish = || {
        let status = Command::new("/usr/bin/tar")
            .env_clear()
            .current_dir(&root)
            .args(["-cf", "-", "--exclude=.git", "."])
            .stdin(Stdio::null())
            .stdout(file.try_clone()?)
            .stderr(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(Error::other(format!("worktree archive: {status}")));
        }
        file.sync_all()?;
        fs::rename(&partial, archive)?;
        File::open(journal)?.sync_all()
    };
    let result = publish();
    if result.is_err() {
        let _ = fs::remove_file(partial);
    }
    result
}

impl LocalSlot {
    fn recover(
        &mut self,
        action: Recovery,
        sample: Progress,
        checkpoint: impl FnOnce(&Path) -> std::io::Result<()>,
        stop: impl FnOnce(),
    ) -> Result<RecoveryReport, Refusal> {
        self.slot.stalled = Some(sample);
        self.record(RecoveryStep::Inspect)?;
        let message = if action == Recovery::ObserveOnly {
            "observed only".to_string()
        } else {
            let archive = self.rescue_path();
            match checkpoint(&archive) {
                Ok(()) => {
                    self.record(RecoveryStep::Checkpoint)?;
                    format!("checkpointed at {}", archive.display())
                }
                Err(error) => format!("checkpoint failed: {error}"),
            }
        };
        let terminated = action == Recovery::InspectCheckpointTerminate;
        if terminated {
            self.record(RecoveryStep::Terminate)?;
            stop();
        }
        Ok(RecoveryReport {
            terminated,
            message,
        })
    }

    pub(crate) fn watch<T>(
        &mut self,
        pid: u32,
        run: &Path,
        hidden: &[PathBuf],
        stop: impl FnOnce() + Send,
        wait: impl FnOnce() -> T,
    ) -> (T, Option<RecoveryReport>) {
        let limits = self.slot.placement.limits;
        let interval = Duration::from_millis((limits.zero_ms / 4).max(1));
        let (done, end) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|scope| {
            let monitor = scope.spawn(move || {
                let mut stall = Stall::default();
                let start = Instant::now();
                while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                    end.recv_timeout(interval)
                {
                    let now = start.elapsed().as_millis() as u64;
                    let sample = tree_progress(pid);
                    if let Some(action) = stall.observe(now, sample, limits) {
                        let report = self.recover(
                            action,
                            sample.expect("observed tree"),
                            |path| checkpoint_worktree(run, hidden, path),
                            stop,
                        );
                        return Some(report.unwrap_or_else(|error| RecoveryReport {
                            terminated: false,
                            message: format!("recovery journal failed: {error}"),
                        }));
                    }
                }
                None
            });
            let result = wait();
            drop(done);
            (result, monitor.join().expect("progress observer"))
        })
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
    kept_logs: Arc<KeptLogs>,
}

impl ProcessPort {
    fn native_run(
        &self,
        permit: &super::native_stop::Permit,
        act: Id,
        request: &[u8],
    ) -> SendOutcome {
        // The native supervisor validates the exact wire and synchronously
        // drains its unit. Its fenced branch goes through admitted_step.
        let run = WireRequest::read(request).and_then(|w| {
            let asked = serde_json::from_slice::<Asked>(&w.payload).ok()?;
            Some((asked, w.payload))
        });
        let Some((asked, payload)) = run.filter(|(a, _)| a.owners || !a.fenced) else {
            return permit.send(self, act, request);
        };
        let Ok(job) = serde_json::from_slice::<JobAsked>(&payload) else {
            return SendOutcome::Failed {
                why: QUEUED.to_string(),
            };
        };
        let start = Compile::for_pack(&asked).and_then(|compile| {
            LocalSlot::start(Path::new(&asked.worktree), compile, job.admission, || {
                Ok(((), std::process::id()))
            })
        });
        let (_, mut slot) = match start {
            Ok(unit) => unit,
            Err(reason) => {
                return SendOutcome::Failed {
                    why: reason.to_string(),
                };
            }
        };
        let answer = permit.send(self, act, request);
        let _ = slot.reaped();
        answer
    }

    /// The port of a vault in these folders: a seat's program reaches neither of them (nor those `hidden` adds);
    /// each path of `kept` (the seats' side of the door) stays reachable.
    pub fn of_vault(data: &str, keys: &str, hidden: &[String], kept: &[&str]) -> ProcessPort {
        let mut folders = vec![data.to_string(), keys.to_string()];
        folders.extend(hidden.iter().cloned());
        ProcessPort {
            confine: Confine::new(&folders, kept),
            kept_logs: Arc::new(KeptLogs {
                vault: Some(Path::new(data).join("program-logs")),
                temporary: OnceLock::new(),
            }),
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
    /// kept job, or this machine has no log for it.
    fn output_of(&self, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        let asked = postcard::from_bytes::<(Id, u64, u64)>(request);
        let (act, from, most) = asked.map_err(|_| not_here("the request names no run's output"))?;
        let active = self
            .runs
            .kept()
            .get(&act)
            .and_then(|run| File::open(run.output.as_ref()?).ok());
        let file = active.or_else(|| File::open(self.kept_logs.path(act)?).ok());
        let read = file.and_then(|mut file| {
            let total = file.metadata().ok()?.len().min(MAX_KEPT_LOG_BYTES);
            let len = most.min(STRETCH).min(total.saturating_sub(from));
            let mut bytes = Vec::new();
            if len != 0 {
                file.seek(SeekFrom::Start(from)).ok()?;
                file.take(len).read_to_end(&mut bytes).ok()?;
            }
            Some((bytes, total))
        });
        Ok(postcard::to_allocvec(&read).expect("plain data"))
    }

    /// What this machine is and by what configuration clippy lints the worktree, and what the inputs of a step hold now.
    fn digest_of(&self, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        let asked = postcard::from_bytes::<(String, Vec<String>)>(request);
        let (worktree, inputs) = asked.map_err(|_| not_here("the request names no inputs"))?;
        let hidden = self.confine.hidden_now();
        let read = super::step_inputs::digests(Path::new(&worktree), &inputs, &hidden);
        let read = read.map_err(not_here)?;
        let config = clippy_config_fingerprint(Path::new(&worktree), &hidden, &[]);
        let config = config.map_err(not_here)?;
        static PLATFORM: OnceLock<Vec<(String, String)>> = OnceLock::new();
        let mut platform = PLATFORM.get_or_init(host_platform).clone();
        platform.extend(config.map(|key| ("clippy_config_key".to_owned(), key)));
        Ok(postcard::to_allocvec(&(platform, read)).expect("plain data"))
    }

    /// The environment of a run of clippy with the target folder it compiles into, one below the folder it was asked
    /// with (this file's head says which). None: the run keeps the environment it was asked with.
    fn clippy_env(
        &self,
        asked: &Asked,
        placement: &AskedPlacement,
    ) -> Result<Option<Vec<(String, String)>>, Refusal> {
        let mut dirs = asked.env.iter().filter(|(name, _)| name == TARGET_DIR);
        let is_clippys = dirs.any(|(_, dir)| is_a_clippy_folder(dir));
        if placement.target_cache_lane != "clippy" && !is_clippys {
            return Ok(None);
        }
        let hidden = self.confine.hidden_now();
        let key = clippy_config_fingerprint(Path::new(&asked.worktree), &hidden, &asked.env);
        let clean = placement.clippy_clean_target_required;
        // The folder of a run that names none, as the pack would have named it.
        let mut unnamed = "target-clippy".to_owned();
        let folder = match key {
            Ok(None) if !clean => return Ok(None),
            Ok(Some(key)) if !clean => {
                if let Some(selection) = &placement.clippy_selection_key {
                    unnamed = format!("{unnamed}/{selection}");
                }
                format!("c-{key}")
            }
            _ => {
                let mut stamp = [0u8; 16];
                let made = getrandom::getrandom(&mut stamp);
                made.map_err(|_| Refusal::new(QUEUED, "no name for a clean target folder"))?;
                format!("clean-{}", core_base::hex::encode(&stamp))
            }
        };
        let mut env = asked.env.clone();
        if !env.iter().any(|(name, _)| name == TARGET_DIR) {
            env.push((TARGET_DIR.into(), String::new()));
        }
        for (_, dir) in env.iter_mut().filter(|(name, _)| name == TARGET_DIR) {
            let given = match dir.trim_end_matches('/') {
                "" => unnamed.as_str(),
                given => given,
            };
            if !given.ends_with(&format!("/{folder}")) {
                *dir = format!("{given}/{folder}");
            }
        }
        Ok(Some(env))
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

/// The pair of a run's environment that names the folder cargo compiles into.
const TARGET_DIR: &str = "CARGO_TARGET_DIR";

/// Where the pack places a run, as far as its clippy goes: whether it runs one, the name of the folder it gave what that
/// selects, and whether only an empty folder will do.
#[derive(Default, Deserialize)]
struct AskedPlacement {
    #[serde(default)]
    target_cache_lane: String,
    #[serde(default)]
    clippy_selection_key: Option<String>,
    #[serde(default)]
    clippy_clean_target_required: bool,
}

/// A request with its placement, which is no part of [`Asked`]: [`ProcessPort::send`] alone goes by it, and once, for
/// every way that a run is started.
#[derive(Deserialize)]
struct PlacedRun {
    #[serde(flatten)]
    asked: Asked,
    #[serde(default)]
    placement: AskedPlacement,
}

/// Whether the pack gave this target folder to a run of clippy: `s-<key>` or `isolated-<key>` in a clippy folder.
fn is_a_clippy_folder(dir: &str) -> bool {
    let parts = dir.split('/').filter(|part| !part.is_empty());
    let parts: Vec<&str> = parts.collect();
    parts.windows(2).any(|pair| {
        let in_clippys = pair[0] == "clippy" || pair[0].ends_with("-clippy");
        in_clippys && (pair[1].starts_with("s-") || pair[1].starts_with("isolated-"))
    })
}

/// The request `wire` of a run, with `env` in the place of the environment it asks for.
fn asked_with(mut wire: WireRequest, env: &[(String, String)]) -> Vec<u8> {
    let run = serde_json::from_slice::<serde_json::Value>(&wire.payload);
    let mut run = run.expect("a run was read from it");
    run["env"] = serde_json::json!(env);
    wire.payload = run.to_string().into_bytes();
    postcard::to_allocvec(&wire).expect("plain data")
}

/// Only the server-resolved admission object supplies a fenced shell's limit.
#[derive(Default, Deserialize)]
struct RunAdmission {
    #[serde(flatten)]
    policy: Policy,
    #[serde(default, rename = "program.run.memory_bytes")]
    memory_bytes: u64,
}

/// What a request says of kept jobs: that the run it asks for is one, whose output is read while it runs; or, in the
/// place of a run, the act of the run to stop.
#[derive(Default, Deserialize)]
#[serde(default)]
struct JobAsked<A = Policy> {
    admission: A,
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
        if core_gate::effect::SendPermit::current()
            .is_some_and(|p| p.binding().slot != act || !p.valid())
        {
            return SendOutcome::Failed {
                why: crate::pool::booking::FENCED.to_string(),
            };
        }
        if let Some(permit) = &self.native {
            return self.native_run(permit, act, request);
        }
        let Some(wire) = WireRequest::read(request) else {
            return SendOutcome::Failed { why: "the port was handed no wire request".to_string() };
        };
        if wire.destination.is_empty() {
            return SendOutcome::Failed { why: "the request names no destination".to_string() };
        }
        let Ok(job) = serde_json::from_slice::<JobAsked<RunAdmission>>(&wire.payload) else {
            return SendOutcome::Failed {
                why: format!("{QUEUED}: invalid program admission settings"),
            };
        };
        if let Some(stop) = job.stop {
            self.runs.stop(stop);
            return sent(&serde_json::json!({}));
        }
        let PlacedRun {
            mut asked,
            placement,
        } = match serde_json::from_slice(&wire.payload) {
            Ok(run) => run,
            Err(e) => return SendOutcome::Failed { why: format!("the request's body is no run: {e}") },
        };
        // Before anything reads the environment, so that every run below, a native builder's too, has the same one.
        let placed;
        let request = match self.clippy_env(&asked, &placement) {
            Ok(None) => request,
            Ok(Some(env)) => {
                asked.env = env;
                placed = asked_with(wire, &asked.env);
                placed.as_slice()
            }
            Err(reason) => {
                return SendOutcome::Failed {
                    why: reason.to_string(),
                };
            }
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
        let compile = match Compile::for_pack(&asked) {
            Ok(job) => job,
            Err(reason) => {
                return SendOutcome::Failed {
                    why: reason.to_string(),
                };
            }
        };
        let tree = if asked.tree { tree_of(&asked.worktree) } else { None };
        // Independent ports may run the same act concurrently. Output and
        // scratch belong to this admission, not to every run of the act.
        let stamp = compile.order.to_hex();
        let out_path = std::env::temp_dir().join(format!("host-node-program-{stamp}.out"));
        let err_path = std::env::temp_dir().join(format!("host-node-program-{stamp}.err"));
        let mut output = File::options();
        output.write(true).create_new(true).mode(0o600);
        let (out_file, err_file) = match (output.open(&out_path), output.open(&err_path)) {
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
                if job.admission.memory_bytes > 0 {
                    command.args(["--memory-bytes", &job.admission.memory_bytes.to_string()]);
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
            compile.command_env(&mut command, &asked.env);
            if let Some(this) = &this {
                command.env("ONEIRON_PROGRAM", this);
            }
        }
        // The program leads a process group of its own, so that the whole of it can be ended at once.
        command.process_group(0);
        let started = Instant::now();
        let start = || {
            let child = command.spawn().map_err(|e| {
                let how = if asked.owners {
                    String::new()
                } else {
                    format!(
                        " (a seat's program is started confined by {}; is it on this machine?)",
                        BWRAP
                    )
                };
                Refusal::new(QUEUED, format!("the program was not started: {e}{how}"))
            })?;
            let group = child.id();
            Ok((child, group))
        };
        let (mut child, mut slot) =
            match LocalSlot::start(Path::new(&asked.worktree), compile, job.admission.policy, start) {
                Ok(unit) => unit,
                Err(reason) => {
                    let _ = std::fs::remove_file(&out_path);
                    let _ = std::fs::remove_file(&err_path);
                    removed(&fresh);
                    return SendOutcome::Failed {
                        why: reason.to_string(),
                    };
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
        let group = child.id();
        let recovery = if fenced {
            // The sandbox supervisor observes and revokes the whole guest.
            wait_unreaped(group);
            None
        } else {
            slot.watch(
                group,
                Path::new(&asked.worktree),
                &self.confine.hidden_now(),
                || super::native_stop::signal_group(group, libc::SIGKILL),
                || wait_unreaped(group),
            )
            .1
        };
        // Detach the watcher before reaping the group, but keep the live file readable
        // until its bounded copy has been published.
        let (stopped, _watched) = {
            let mut runs = self.runs.kept();
            let run = runs.entry(act).or_default();
            (run.stopped, run.watched.take())
        };
        if stopped {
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
        if job.live {
            // The fenced guest already interleaves both streams on the runner's stderr.
            // Outside the fence preserve stdout offsets and append the separate stderr.
            let log = if fenced { &err_path } else { &out_path };
            let errors = (!fenced).then_some(err_path.as_path());
            let _ = self.kept_logs.keep(act, &stamp, log, errors);
        }
        self.runs.ended(act);
        let status = match status {
            Ok(status) => status,
            Err(_) => {
                let _ = std::fs::remove_file(&out_path);
                let _ = std::fs::remove_file(&err_path);
                return SendOutcome::Unknown;
            }
        };
        if group_empty(group) {
            let _ = slot.reaped();
        }
        let mut body = if stopped || recovery.as_ref().is_some_and(|r| r.terminated) {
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
        body["compile"] = serde_json::json!(&slot.slot);
        if let Some(report) = recovery {
            let mut message = format!("{WEDGED}: {}", report.message);
            if report.terminated {
                message.push_str(&format!("; cancelled group {group}"));
            }
            body["err"]
                .as_array_mut()
                .expect("program errors")
                .insert(0, message.into());
        }
        sent(&body)
    }

    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        // A program started by a host that has since stopped is gone with it, and nobody saw its end.
        LookUp::CannotTell
    }
}

#[cfg(test)]
pub(super) mod tests {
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
    fn build_bench_c4_kept_log_readable_in_stretches_after_run_ends() {
        let disk = Machine::new();
        let vault = || {
            ProcessPort::of_vault(
                disk.data().to_str().unwrap(),
                disk.keys().to_str().unwrap(),
                &[],
                &[],
            )
        };
        let work = disk.folder();
        let run = |port: &ProcessPort, live: bool, command: &str| {
            let request = wire(json!({
                "worktree": work, "command": command, "owners": true,
                "env": [], "keep": 20, "live": live,
            }));
            let SendOutcome::Sent { answer } = port.send(act(), &request) else {
                panic!("run not sent");
            };
            let far = FarAnswer::read(&answer).unwrap();
            let body: Value = serde_json::from_slice(&far.body).unwrap();
            assert_eq!(body["exit"], 0);
            let stamp = body["compile"]["job"]["order"].as_str().unwrap();
            for suffix in ["out", "err"] {
                let name = format!("host-node-program-{stamp}.{suffix}");
                assert!(!std::env::temp_dir().join(name).exists());
            }
            body
        };
        let read = |port: &ProcessPort, from: u64| {
            let request = postcard::to_allocvec(&(act(), from, STRETCH * 2)).unwrap();
            let answer = port.output_of(&request).unwrap();
            postcard::from_bytes::<Option<(Vec<u8>, u64)>>(&answer).unwrap()
        };
        let port = vault();
        run(&port, false, "echo not-kept");
        assert!(read(&port, 0).is_none());
        let command = "seq 1 16000; echo diagnostic >&2";
        let body = run(&port, true, command);
        assert_eq!(body["out"].as_array().unwrap().len(), 20);
        let expected = (1..=16000)
            .map(|n| format!("{n}\n"))
            .chain(["diagnostic\n".to_string()])
            .collect::<String>();
        let (mut all, total) = read(&port, 0).unwrap();
        assert_eq!(total as usize, expected.len());
        assert_eq!(all.len() as u64, STRETCH);
        drop(port);
        let (rest, after_restart) = read(&vault(), STRETCH).unwrap();
        assert_eq!(after_restart, total);
        all.extend(rest);
        assert_eq!(all, expected.as_bytes());
    }

    #[test]
    fn build_bench_c4_platform_includes_toolchain_and_blink_stamps() {
        let disk = Machine::new();
        let input = (disk.folder().to_str().unwrap(), Vec::<String>::new());
        let request = postcard::to_allocvec(&input).unwrap();
        let digest = ProcessPort::default().digest_of(&request).unwrap();
        type Digests = Vec<([u8; 32], u64)>;
        let (platform, _): (Vec<(String, String)>, Digests) =
            postcard::from_bytes(&digest).unwrap();
        let names = platform
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names, ["os", "arch", "rustc", "cargo", "cargo_blink"]);
        assert!(platform.iter().all(|(_, value)| !value.is_empty()));
        let stamps = |blink| platform_with_tools(None, Some("cargo 1"), blink);
        let old = stamps(Some("0.3.3"));
        let new = stamps(Some("0.4.0"));
        assert_eq!(new, stamps(Some("0.4.0")));
        assert_eq!(new[2].1, "absent");
        assert_eq!(old[..4], new[..4]);
        assert_ne!(old[4], new[4]);
    }

    /// Writes a file of a worktree, and makes the folders it stands in.
    fn lay(tree: &Path, at: &str, text: &str) {
        let file = tree.join(at);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    /// A worktree with a cargo workspace of one member, and with no configuration of clippy's.
    fn workspace() -> Machine {
        let disk = Machine::new();
        let manifest = "[workspace]\nmembers = [\"crates/*\"]\n";
        lay(disk.folder(), "Cargo.toml", manifest);
        let alpha = "[package]\nname = \"alpha\"\n";
        lay(disk.folder(), "crates/alpha/Cargo.toml", alpha);
        disk
    }

    fn config_key(tree: &Path) -> String {
        let key = clippy_config_fingerprint(tree, &[], &[]);
        key.unwrap().expect("a cargo workspace")
    }

    #[test]
    fn clippy_config_key_invalidates_on_first_workspace_or_member_clippy_toml_and_membership_change()
     {
        let disk = workspace();
        let tree = disk.folder();
        let bare = config_key(tree);
        assert!(core_base::hex::is_lower_hex(&bare, Some(16)), "{bare}");
        lay(tree, "crates/alpha/src/lib.rs", "");
        assert_eq!(config_key(tree), bare);

        let mut keys = std::collections::BTreeSet::from([bare.clone()]);
        let mut is_new_with = |at: &str, text: &str| {
            lay(tree, at, text);
            assert!(keys.insert(config_key(tree)), "{at}: {text:?}");
        };
        is_new_with("clippy.toml", "");
        is_new_with("clippy.toml", "msrv = \"1.80\"\n");
        std::fs::remove_file(tree.join("clippy.toml")).unwrap();
        assert_eq!(config_key(tree), bare);
        is_new_with("crates/alpha/clippy.toml", "");
        is_new_with("crates/alpha/.clippy.toml", "");
        // Clippy looks upward from the package, so it finds this one too.
        is_new_with("crates/clippy.toml", "");
        is_new_with("crates/beta/Cargo.toml", "[package]\nname = \"beta\"\n");
        is_new_with("Cargo.toml", "[workspace]\nmembers = [\"crates/beta\"]\n");
    }

    /// A member's first `clippy.toml` changes the key however the manifest names the member, and one of a folder that is
    /// no member does not. `cargo metadata` of Cargo 1.96 has the members of the first two lists so.
    #[test]
    fn clippy_config_key_is_made_of_the_members_that_cargo_reads_in_the_manifest() {
        let disk = workspace();
        let tree = disk.folder();
        let beta = "[package]\nname = \"beta\"\n";
        lay(tree, "crates/beta/Cargo.toml", beta);
        let has_alpha = |manifest: &str| {
            lay(tree, "Cargo.toml", manifest);
            let before = config_key(tree);
            lay(tree, "crates/alpha/clippy.toml", "");
            let after = config_key(tree);
            std::fs::remove_file(tree.join("crates/alpha/clippy.toml")).unwrap();
            after != before
        };
        for manifest in [
            "[workspace]\nmembers = ['crates/alpha']",
            "[workspace] # [a]\nmembers = [ # all\n  \"crates/beta\", # \"b\"\n  \"./crates/al?ha/\",\n]",
            "workspace.members = [\"crates/*\"]",
            "[workspace]\nmembers = [\"*/a*a\"]\nexclude = [\"crates/al\", \"crates/*\"]",
            "[workspace]\nmembers = [\"crates/alpha\"]\nexclude = [\"crates\"]",
            "[package]\nname = \"a\"\ndescription = \"\"\"\n[a]\n\"b\"\"\"\"\n[workspace]\nmembers = [\"crates/*\"]",
        ] {
            assert!(has_alpha(manifest), "{manifest}");
        }
        for manifest in [
            "[package]\nname = \"a\"",
            "[workspace]\nmembers = [\"crates/b*\"]",
            "[workspace]\nmembers = [\"crates/*\"]\nexclude = [\"crates/alpha\"]",
            "[workspace]\nmembers = [\"crates/beta\"]\nmetadata.members = [\"crates/*\"]",
            "[package]\nname = \"a\"\ndescription = '''\n[workspace]\nmembers = [\"crates/*\"]\n'''",
        ] {
            assert!(!has_alpha(manifest), "{manifest}");
        }
        for not_understood in [
            "[workspace]\nmembers = [\"**/alpha\"]",
            "[workspace]\nmembers = [\"crates/[a]lpha\"]",
            "[workspace]\nmembers = [\"crates/../crates/alpha\"]",
            "workspace = { members = [\"crates/*\"] }",
            "[package]\nname = \"a",
        ] {
            lay(tree, "Cargo.toml", not_understood);
            let key = clippy_config_fingerprint(tree, &[], &[]);
            assert!(key.is_err(), "{not_understood}");
        }
    }

    /// The target folder that a program is given, in a run of the Owner's own and then in one behind the fence, where a
    /// script of the worktree stands for the sandbox runner and says which pair it was handed.
    fn target_dirs(
        port: &ProcessPort,
        tree: &Path,
        env: &[(&str, &str)],
        placement: &Value,
    ) -> [String; 2] {
        let runner = r#"
            for word in "$@"; do
                case $word in CARGO_TARGET_DIR=*) dir=${word#*=} ;; esac
            done
            printf '{"exit":0,"out":["%s"],"err":[]}' "$dir"
        "#;
        lay(tree, "sandbox-run", runner);
        let port = port.clone().with_program(Some("/bin/sh".into()));
        [true, false].map(|owners| {
            let request = wire(json!({
                "worktree": tree, "command": "printf %s \"$CARGO_TARGET_DIR\"", "env": env,
                "keep": 20, "owners": owners, "fenced": true, "placement": placement,
            }));
            let SendOutcome::Sent { answer } = port.send(act(), &request) else {
                panic!("run not sent");
            };
            let answer = FarAnswer::read(&answer).unwrap();
            let body: Value = serde_json::from_slice(&answer.body).unwrap();
            let dir = body["out"][0].as_str();
            dir.unwrap_or_else(|| panic!("{body}")).to_owned()
        })
    }

    /// The placement of a run whose clippy makes one selection.
    fn one_selection() -> Value {
        json!({
            "target_cache_lane": "clippy", "clippy_selection_key": "s-abc",
            "clippy_clean_target_required": false,
        })
    }

    /// Asserts that each of these is a folder of its own in `below`.
    fn are_clean(dirs: [String; 2], below: &str) {
        assert_ne!(dirs[0], dirs[1]);
        for dir in dirs {
            let stamp = dir.strip_prefix(&format!("{below}/clean-"));
            let is_stamp = |stamp| core_base::hex::is_lower_hex(stamp, Some(32));
            assert!(stamp.is_some_and(is_stamp), "{dir}");
        }
    }

    #[test]
    fn clippy_config_key_fails_closed_on_escaping_symlink_or_hidden_config() {
        let (disk, elsewhere) = (workspace(), Machine::new());
        let tree = disk.folder();
        // The vault lies in this worktree, so that a link leads to it and not out.
        lay(&disk.data(), "clippy.toml", "");
        lay(elsewhere.folder(), "clippy.toml", "");
        let (data, keys) = (disk.data(), disk.keys());
        let (data, keys) = (data.to_str().unwrap(), keys.to_str().unwrap());
        let port = ProcessPort::of_vault(data, keys, &[], &[]);
        let asked = (tree.to_str().unwrap(), vec!["Cargo.toml"]);
        let asked = postcard::to_allocvec(&asked).unwrap();
        let warm = "/tmp/target-clippy/s-abc";
        let env = [("CARGO_TARGET_DIR", warm)];

        let config = tree.join("crates/alpha/clippy.toml");
        let link_to = |to: &Path| std::os::unix::fs::symlink(to, &config).unwrap();
        let outside = elsewhere.folder().join("clippy.toml");
        let hidden = disk.data().join("clippy.toml");
        for to in [outside, hidden, tree.join("nowhere"), tree.join("crates")] {
            link_to(&to);
            let refused = port.digest_of(&asked).unwrap_err().to_string();
            assert!(refused.contains("crates/alpha/clippy.toml"), "{refused}");
            are_clean(target_dirs(&port, tree, &env, &one_selection()), warm);
            std::fs::remove_file(&config).unwrap();
            port.digest_of(&asked).expect("it is absent again");
        }
        let elsewhere = elsewhere.folder().to_str().unwrap();
        let conf_dir = [env[0], ("CLIPPY_CONF_DIR", elsewhere)];
        are_clean(target_dirs(&port, tree, &conf_dir, &one_selection()), warm);

        // A link that stays in the worktree is followed.
        lay(tree, "lints/clippy.toml", "");
        link_to(Path::new("../../lints/clippy.toml"));
        let before = config_key(tree);
        lay(tree, "lints/clippy.toml", "msrv = \"1.80\"\n");
        assert_ne!(config_key(tree), before);
    }

    #[test]
    fn clippy_send_scopes_target_dir_by_config_key_and_clean_flag() {
        let disk = workspace();
        let (tree, port) = (disk.folder(), ProcessPort::default());
        let warm = "/tmp/target-clippy/s-abc";
        let dirs = |dir: &str, placement: &Value| {
            target_dirs(&port, tree, &[("CARGO_TARGET_DIR", dir)], placement)
        };
        let shared = one_selection();
        let k0 = config_key(tree);
        let first = format!("{warm}/c-{k0}");
        // Asked again with the folder it was given, it stays there.
        for asked in [warm, "/tmp/target-clippy/s-abc/", &first] {
            assert_eq!(dirs(asked, &shared), [first.as_str(); 2], "{asked}");
        }
        lay(tree, "crates/alpha/clippy.toml", "");
        let k1 = config_key(tree);
        assert_ne!(k1, k0);
        assert_eq!(dirs(warm, &shared), [format!("{warm}/c-{k1}").as_str(); 2]);

        let conf_dir = [("CARGO_TARGET_DIR", warm), ("CLIPPY_CONF_DIR", "conf")];
        lay(tree, "conf/clippy.toml", "");
        let before = target_dirs(&port, tree, &conf_dir, &shared);
        lay(tree, "conf/clippy.toml", "msrv = \"1.80\"\n");
        assert_ne!(target_dirs(&port, tree, &conf_dir, &shared), before);

        let mut clean = shared.clone();
        clean["clippy_clean_target_required"] = json!(true);
        are_clean(dirs(warm, &clean), warm);
        are_clean(target_dirs(&port, tree, &[], &clean), "target-clippy");
        let unnamed = format!("target-clippy/s-abc/c-{k1}");
        assert_eq!(
            target_dirs(&port, tree, &[], &shared),
            [unnamed.as_str(); 2]
        );

        // A request that says nothing of clippy is known by its folder.
        let isolated = "/tmp/t-clippy/isolated-1f";
        let scoped = format!("{isolated}/c-{k1}");
        assert_eq!(dirs(isolated, &json!({})), [scoped.as_str(); 2]);
        for other in ["/tmp/t", "/tmp/t-clippy", "/tmp/s-abc"] {
            let placement = json!({"target_cache_lane": "default"});
            assert_eq!(dirs(other, &placement), [other; 2]);
        }
        let no_cargo = Machine::new();
        let env = [("CARGO_TARGET_DIR", warm)];
        assert_eq!(
            target_dirs(&port, no_cargo.folder(), &env, &shared),
            [warm; 2]
        );
    }

    #[test]
    fn digest_of_includes_clippy_config_key_for_cargo_worktree_and_updates_on_clippy_toml() {
        let disk = workspace();
        let tree = disk.folder();
        let platform = || {
            let asked = (tree.to_str().unwrap(), vec!["crates/alpha/Cargo.toml"]);
            let asked = postcard::to_allocvec(&asked).unwrap();
            let digest = ProcessPort::default().digest_of(&asked).unwrap();
            type Digests = Vec<([u8; 32], u64)>;
            let (platform, _) =
                postcard::from_bytes::<(Vec<(String, String)>, Digests)>(&digest).unwrap();
            platform
        };
        let said = || ("clippy_config_key".to_owned(), config_key(tree));
        let before = platform();
        assert_eq!(before[5..], [said()]);
        lay(tree, "clippy.toml", "");
        let after = platform();
        assert_eq!(after[5..], [said()]);
        assert_eq!(after[..5], before[..5]);
        assert_ne!(after[5], before[5]);
    }

    // bubblewrap needs Linux namespaces. Exercise the same process result on
    // other hosts through the owner's shell, never by retrying a refused seat.
    fn command_request(mut payload: Value) -> Value {
        if !cfg!(target_os = "linux") {
            payload["owners"] = json!(true);
        }
        payload
    }

    #[test]
    fn a_seat_with_no_bwrap_cannot_run_the_available_shell() {
        let dir = tempfile::tempdir().unwrap();
        let tree = dir.path();
        std::os::unix::fs::symlink("/bin/sh", tree.join("sh")).unwrap();
        let request = wire(json!({
            "worktree": tree, "command": "echo ran > out",
            "env": [["PATH", tree]], "keep": 20,
        }));
        let SendOutcome::Failed { why } = ProcessPort::default().send(act(), &request) else {
            panic!("seat command accepted without bwrap")
        };
        assert!(why.contains("not started") && why.contains("bwrap"), "{why}");
        assert!(!tree.join("out").exists());
    }

    #[test]
    fn a_run_answers_with_its_exit_and_its_last_lines_and_a_missing_worktree_fails() {
        let dir = tempfile::tempdir().expect("a folder for the run");
        let worktree = dir.path().to_string_lossy().into_owned();
        let request = wire(command_request(json!({
            "worktree": worktree,
            "command": r#"printf 'a\nb\n'; echo "$M2_RUN_WORD" 1>&2; exit 3"#,
            "env": [["M2_RUN_WORD", "walnut"]],
            "keep": 20,
        })));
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
            let request = wire(command_request(json!({
                "worktree": worktree, "command": command,
                "env": [], "keep": 20, "tree": true,
            })));
            let SendOutcome::Sent { answer } = ProcessPort::default().send(act(), &request) else { panic!("the run is sent") };
            serde_json::from_slice::<Value>(&FarAnswer::read(&answer).expect("the answer reads").body).expect("JSON")
        };
        // the tree is read before the program starts: a program that changes a tracked file does not change it
        assert_eq!(body("echo two > a")["tree"], json!({ "commit": head.trim(), "changed": false }));
        assert_eq!(body("true")["tree"], json!({ "commit": head.trim(), "changed": true }));
    }

    use crate::outside::job_journal::{DispatchFence, Fleet, Journal, Probe, Slot, State};
    use crate::outside::local_scope::measure::{CapacityReport, Supply};
    use crate::outside::rented::{Funding, Quote};
    use crate::pool::booking::{Admission, FENCED, FUNDING, Ranking, STALE, StalePolicy};
    use core_gate::effect::SendPermit;
    use core_line::{HeldFor, ThisMachine};
    use core_machine::{MachineId, MachinePart};
    use core_pack_api::decls::setting::Value as Setting;
    use core_rows::scope::Moment;
    use pack_program::keys;
    use proofs_host::models::{Rows, id, stamp};
    use proofs_host::{Build, Machine, Vault, log_place};
    use std::sync::atomic::{AtomicUsize, Ordering};

    // Capture the real grant and the pack's resolved program settings at the
    // same port invocation. Nothing in the tests can construct a D7 permit.
    #[derive(Default)]
    struct Starts(Mutex<Option<(SendPermit, Policy)>>);

    impl OutsidePort for Starts {
        fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
            let permit = SendPermit::current().unwrap();
            assert_eq!(permit.binding().slot, act);
            let wire = WireRequest::read(request).unwrap();
            let policy = serde_json::from_slice::<JobAsked>(&wire.payload)
                .unwrap()
                .admission;
            *self.0.lock().unwrap() = Some((permit, policy));
            sent(&json!({"exit": 0, "millis": 1, "out": [], "err": []}))
        }

        fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
            LookUp::CannotTell
        }
    }

    impl Starts {
        fn vault(self: &Arc<Self>) -> Vault {
            let mut vault = Vault::open(
                Build::default()
                    .with_pack(pack_program::declaration(), pack_program::body())
                    .with_outside(pack_program::PORT, self.clone()),
            );
            vault.install(&pack_program::declaration());
            vault
        }

        fn capture(&self, vault: &mut Vault, work: &str) -> (SendPermit, Admission) {
            let request = pack_program::forms::RunArgs {
                work: work.into(),
                worktree: "/workspace".into(),
                command: "cargo test -j2".into(),
                expect: String::new(),
                env: vec![],
            };
            let _: pack_program::forms::StartSeen =
                vault.owner(pack_program::verbs::RUN, &request, log_place());
            vault.tick_after(1);
            let (permit, limits) = self.0.lock().unwrap().take().expect("program.process send");
            (
                permit,
                Admission {
                    place: log_place(),
                    limits,
                    concurrency: 4,
                    peers: vec![id("local"), id("remote")],
                },
            )
        }
    }

    fn compile(p: &SendPermit, kind: StartKind) -> Compile {
        let mut job = Compile::local(
            kind,
            "cargo test -j2",
            [("CARGO_BUILD_JOBS", "3")].into_iter(),
        )
        .unwrap();
        job.order = p.binding().slot;
        job.need.ram = 1 << 30;
        job.need.disk = 1 << 30;
        job.requires.push("rust".into());
        job.affinity = Some(id("tree"));
        job
    }

    pub(in crate::outside) fn capacity(supply: Supply) -> CapacityReport {
        let local = supply == Supply::Home;
        CapacityReport {
            measured: Moment(100_000),
            peer: if local { id("local") } else { id("remote") },
            slot: if local { id("a") } else { id("b") },
            generation: 9,
            supply,
            quota: Footprint {
                tokens: 4,
                ram: 10 << 30,
                disk: 10 << 30,
            },
            reserved: Footprint::default(),
            load_milli: Some(900),
            memory_pressure_permille: Some(2),
            capabilities: vec!["rust".into()],
            warm: local.then_some(id("tree")),
        }
    }

    struct Workers {
        reports: Vec<CapacityReport>,
        starts: AtomicUsize,
        paid: AtomicUsize,
        state: Probe,
        revoke_at_release: Option<core_gate::effect::Cancellation>,
    }

    impl Workers {
        fn offering(reports: Vec<CapacityReport>) -> Self {
            Self {
                reports,
                starts: AtomicUsize::new(0),
                paid: AtomicUsize::new(0),
                state: Probe::Running,
                revoke_at_release: None,
            }
        }
    }

    impl Fleet for Workers {
        fn observe(&self) -> Result<(Moment, Vec<CapacityReport>), Refusal> {
            if let Some(cut) = &self.revoke_at_release {
                cut.stop();
            }
            Ok((Moment(100_000), self.reports.clone()))
        }
        fn release(&self, slot: &Slot) -> Probe {
            self.starts.fetch_add(1, Ordering::SeqCst);
            if let Supply::Paid(quote) = slot.placement.report.supply {
                assert_eq!(slot.reservation.as_ref().unwrap().quote.id, quote);
                self.paid.fetch_add(1, Ordering::SeqCst);
            }
            self.state
        }
        fn inspect(&self, slot: &Slot) -> Probe {
            assert_eq!(slot.placement.report.generation, 9);
            self.state
        }
    }

    fn write(book: &mut Rows, batch: core_rows::store::Batch) {
        for want in batch.wants {
            let core_rows::store::Want::Put(draft) = want else {
                panic!("not a Line update")
            };
            let (key, value) = draft.stamped(&stamp("Line"));
            book.0.insert(key, value);
        }
    }

    fn reserved(order: Id, here: ThisMachine<'_>) -> (Quote, Rows) {
        use core_line::{Cap, GrantMaximum, HoldAnswer, HoldRequest, LineSpec, Unit, UnitClass};
        let mut book = Rows::default();
        let spec = LineSpec {
            payer: id("payer"),
            unit: Unit::new(UnitClass::Cash, Name::new("usd")),
            place: log_place(),
            issuer: Some(here.machine),
        };
        let (line, opened) = core_line::open_line(&book, &here, &spec, id("opened")).unwrap();
        write(&mut book, opened);
        let quote = Quote {
            id: id("confirmed"),
            order,
            peer: id("remote"),
            slot: id("b"),
            generation: 9,
            until: Moment(110_000),
            amount: 7,
            unit: spec.unit.clone(),
            line,
            payer: spec.payer,
        };
        let hold = HoldRequest {
            line,
            amount: 7,
            unit: spec.unit,
            held_for: HeldFor::Act(order),
        };
        let max = GrantMaximum {
            grant: id("scoped"),
            line,
            maximum: 7,
        };
        let HoldAnswer::Held { batch, .. } =
            core_line::hold(&book, &here, &hold, Cap::AtMost(7), Some(&max)).unwrap()
        else {
            panic!("hold")
        };
        write(&mut book, batch);
        (quote, book)
    }

    #[test]
    fn p30_explicit_rust_test_threads_and_cargo_build_jobs_are_never_widened() {
        let job = Compile::local(StartKind::Pack, "cargo test -j8", std::iter::empty()).unwrap();
        for (jobs, tests, expected) in [
            ("8", "1", ["8", "1"]),
            ("1", "8", ["1", "8"]),
            ("12", "32", ["8", "8"]),
        ] {
            let pairs = [
                ("CARGO_BUILD_JOBS".to_string(), jobs.to_string()),
                ("RUST_TEST_THREADS".to_string(), tests.to_string()),
            ];
            let mut command = Command::new("sh");
            job.command_env(&mut command, &pairs);
            let shell = pairs.each_ref().map(|(k, v)| format!("{k}={v}"));
            let env = crate::sandbox_run::shell_env(&job, &shell.each_ref().map(String::as_str));
            for ((key, _), width) in pairs.iter().zip(expected) {
                let actual = command
                    .get_envs()
                    .find(|(k, _)| *k == key.as_str())
                    .unwrap();
                assert_eq!(actual.1.unwrap(), width);
                assert!(env.contains(&format!("{key}={width}")));
            }
        }
    }

    #[test]
    fn macos_thread_state_waiting_is_not_counted_as_blocked() {
        for (state, blocked) in [(mach::TH_STATE_WAITING, 0), (mach::TH_STATE_STOPPED, 1)] {
            let mut sample = ProcessProgressSample {
                progress: Progress::default(),
                expected_threads: 1,
                runnable: 0,
            };
            sample.count_macos_thread(state).unwrap();
            assert_eq!(fold_tree_progress(&[sample]).unwrap().blocked, blocked);
        }
    }

    #[test]
    fn process_tree_progress_fold_preserves_blocked_only_when_every_worker_blocked() {
        let parent = ProcessProgressSample {
            progress: Progress {
                cpu_ticks: 7,
                io_bytes: 12,
                jobserver_ops: 2,
                workers: 43,
                blocked: 1,
            },
            expected_threads: 1,
            runnable: 0,
        };
        let mut child = ProcessProgressSample {
            progress: Progress {
                cpu_ticks: 5,
                io_bytes: 22,
                jobserver_ops: 4,
                workers: 90,
                blocked: 2,
            },
            expected_threads: 2,
            runnable: 0,
        };
        let mut total = Progress {
            cpu_ticks: 12,
            io_bytes: 34,
            jobserver_ops: 6,
            workers: 133,
            blocked: 3,
        };
        assert_eq!(fold_tree_progress(&[parent, child]), Some(total));
        child.progress.blocked -= 1;
        assert_eq!(fold_tree_progress(&[parent, child]), None);
        child.runnable = 1;
        total.blocked = 0;
        assert_eq!(fold_tree_progress(&[child, parent]), Some(total));
        child.progress.io_bytes = u64::MAX;
        assert_eq!(fold_tree_progress(&[parent, child]), None);
        assert_eq!(fold_tree_progress(&[]), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn p30_multithreaded_wait_on_active_worker_is_not_misclassified_as_wedged() {
        use proofs_host::program::{Staying, wait_for};

        let script = r#"
import os, select, sys, threading

def worker():
    print(os.getpid(), flush=True)
    select.select([sys.stdin], [], [])

t = threading.Thread(target=worker)
t.start()
t.join()
"#;
        let mut child = Staying::started(
            Command::new("python3")
                .args(["-c", script])
                .process_group(0),
        );
        let pid = child.hear().as_u64().unwrap() as u32;
        let sample = wait_for("main waiting in join", || {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            stat.rsplit_once(") ")?.1.starts_with("S ").then_some(())?;
            tree_progress(pid)
        });
        assert_eq!(sample.blocked, 0);
        let policy = Policy::default();
        let mut stall = Stall::default();
        for now in [0, policy.zero_ms, policy.zero_ms * 2] {
            assert_eq!(stall.observe(now, Some(sample), policy), None);
        }
        crate::outside::native_stop::signal_group(pid, libc::SIGSTOP);
        let frozen = wait_for("both threads stopped", || {
            tree_progress(pid).filter(|p| p.blocked == 2)
        });
        assert_eq!(stall.observe(0, Some(frozen), policy), None);
        assert_eq!(
            stall.observe(policy.zero_ms, Some(frozen), policy),
            Some(Recovery::InspectCheckpointTerminate)
        );
        crate::outside::native_stop::signal_group(pid, libc::SIGCONT);
        child.let_go();
        assert!(child.ended().status.success());
    }

    #[test]
    fn p30_single_compile_queue_races_shell_and_scheduled_starts_and_queues_mis_sized_with_zero_paid()
     {
        let starts = Arc::new(Starts::default());
        let mut vault = starts.vault();
        let (shell, grant) = starts.capture(&mut vault, "shell");
        let (scheduled, _) = starts.capture(&mut vault, "scheduled");
        let disk = Machine::new();
        let machine = MachineId(id("local"));
        let journal = Journal::init(disk.folder(), machine).unwrap();
        let mut second = capacity(Supply::Home);
        second.slot = id("second");
        let mut workers = Workers::offering(vec![capacity(Supply::Home), second]);
        let barrier = std::sync::Barrier::new(2);
        let one = |p: &SendPermit, kind| {
            let concurrent = Journal::open(disk.folder(), machine).unwrap();
            let job = compile(p, kind);
            barrier.wait();
            concurrent.dispatch(&job, &grant, grant.decision(), None, &workers, p)
        };
        let (a, b) = std::thread::scope(|s| {
            let left = s.spawn(|| one(&shell, StartKind::Shell));
            let right = one(&scheduled, StartKind::Scheduled);
            (left.join().unwrap(), right)
        });
        let (Ok(won), Err(queued)) = (if a.is_ok() { (a, b) } else { (b, a) }) else {
            panic!("exactly one fits")
        };
        assert_eq!(queued.word, QUEUED);
        assert_eq!(won.job.need.tokens, 3);
        assert_eq!(workers.starts.load(Ordering::SeqCst), 1);
        workers.state = Probe::EmptyClean;
        journal.reconcile(won.job.order, &workers).unwrap();
        workers.state = Probe::Running;
        workers.reports.truncate(1);
        let (p, _) = starts.capture(&mut vault, "heavy");
        let mut heavy = compile(&p, StartKind::Test);
        heavy.need.ram = 10 << 30;
        let dispatch =
            |fleet: &Workers| journal.dispatch(&heavy, &grant, grant.decision(), None, fleet, &p);
        assert_eq!(dispatch(&workers).unwrap_err().word, QUEUED);
        let mut cloud = capacity(Supply::Paid(id("confirmed")));
        cloud.quota.ram = 32 << 30;
        workers.reports = vec![cloud];
        assert_eq!(dispatch(&workers).unwrap_err().word, FUNDING);
        assert_eq!(workers.paid.load(Ordering::SeqCst), 0);

        vault.put_setting(keys::FUNDING_MAX_NEW_SPEND, Setting::Int(7));
        let (p, grant) = starts.capture(&mut vault, "funded");
        heavy.order = p.binding().slot;
        let machines = MachinePart::one_machine(id("issuer"));
        let issuer = ThisMachine {
            machines: &machines,
            machine: machines.the_one_machine().unwrap(),
        };
        let (quote, mut book) = reserved(heavy.order, issuer);
        let buy =
            |funding| journal.dispatch(&heavy, &grant, grant.decision(), funding, &workers, &p);
        assert_eq!(buy(None).unwrap_err().word, FUNDING);
        let funding = Funding {
            confirmed: &quote,
            book: &book,
            issuer,
        };
        let paid = buy(Some(&funding)).unwrap();
        let charge = paid.reservation.as_ref().unwrap();
        assert_eq!(charge.quote.amount, 7);
        assert_eq!(paid.placement.report.peer, quote.peer);
        assert_eq!(buy(Some(&funding)).unwrap(), paid);
        assert_eq!(workers.paid.load(Ordering::SeqCst), 1);
        let batch = journal.acknowledge_purchase(&funding).unwrap();
        write(&mut book, batch);
        let duplicate = Funding {
            confirmed: &quote,
            book: &book,
            issuer,
        };
        let reopened = Journal::open(disk.folder(), machine).unwrap();
        let again = reopened.acknowledge_purchase(&duplicate).unwrap();
        assert!(again.wants.is_empty());
        let count = core_line::read_line_count(&book, &quote.line).unwrap();
        assert_eq!((count.held, count.spent), (0, 7));
    }

    #[test]
    fn p30_reopen_after_worker_loss_and_dup_ack_prevents_reissue_and_semaphore_leak() {
        use crate::outside::job_journal::volume::{Pressure, WorkspacePool};
        use pack_sandbox_runner::keys as sandbox;
        use proofs_host::program::{Staying, wait_for};
        let starts = Arc::new(Starts::default());
        let mut vault = starts.vault();
        let disk = Machine::new();
        let machine = MachineId(id("local"));
        let (p, grant) = starts.capture(&mut vault, "compile");
        let job = compile(&p, StartKind::Scheduled);
        let mut workers = Workers::offering(vec![capacity(Supply::Home)]);
        workers.state = Probe::Unknown;
        let issue = |j: &Journal, fleet: &Workers| {
            j.dispatch(&job, &grant, grant.decision(), None, fleet, &p)
        };
        let first = Journal::init(disk.folder(), machine).unwrap();
        assert_eq!(issue(&first, &workers).unwrap().state, State::Uncertain);
        drop(first);
        let reopened = Journal::open(disk.folder(), machine).unwrap();
        assert_eq!(issue(&reopened, &workers).unwrap().state, State::Uncertain);
        let (p2, next) = starts.capture(&mut vault, "another");
        let other = compile(&p2, StartKind::Test);
        let try_next =
            |fleet: &Workers| reopened.dispatch(&other, &next, next.decision(), None, fleet, &p2);
        assert_eq!(try_next(&workers).unwrap_err().word, QUEUED);
        workers.state = Probe::Running;
        for _ in 0..2 {
            assert_eq!(
                reopened.reconcile(job.order, &workers).unwrap().state,
                State::Running
            );
        }
        assert_eq!(try_next(&workers).unwrap_err().word, QUEUED);
        workers.state = Probe::EmptyClean;
        for _ in 0..2 {
            assert_eq!(
                reopened.reconcile(job.order, &workers).unwrap().state,
                State::Closed
            );
        }
        workers.state = Probe::Running;
        assert_eq!(issue(&reopened, &workers).unwrap().state, State::Closed);
        assert_eq!(try_next(&workers).unwrap().state, State::Running);
        assert_eq!(workers.starts.load(Ordering::SeqCst), 2);

        let mut home = Vault::open(Build::default().with_pack(
            pack_sandbox_runner::declaration(),
            pack_sandbox_runner::body(),
        ));
        home.install(&pack_sandbox_runner::declaration());
        home.put_setting(
            sandbox::WORKSPACE_ALLOW_DEGRADED_PLACEMENT,
            Setting::Bool(true),
        );
        home.put_setting(sandbox::WORKSPACE_RESCUE_RESERVE_BYTES, Setting::Int(4096));
        let build = Machine::new();
        let root = home.machine.data();
        let pool = WorkspacePool::open(home.host().gate(), &root, build.folder()).unwrap();
        let row = home.keep_record(
            "compile",
            core_rows::scope::Place::whole_world(id("project")),
        );
        let who = core_store::FolderLease {
            row: row.clone(),
            machine: machine.id(),
            attempt: job.order,
        };
        let inputs = [("source".to_string(), (row, b"original".as_slice()))].into();
        let mut work = pool
            .materialize(who, job.order, id("domain"), &inputs)
            .unwrap();
        let workspace = work.report().slot;
        let src = work.start_build().unwrap().join("src");
        let fixture = |script| {
            let mut cmd = Command::new("sh");
            cmd.args(["-c", script]).current_dir(&src).process_group(0);
            let mut child = Staying::started(&mut cmd);
            let pid = child.hear().as_u64().unwrap() as u32;
            (child, pid)
        };
        let (active, running) = fixture("echo $$; while test ! -e done; do :; done");
        let wedge = Compile::local(StartKind::Shell, "cargo test", std::iter::empty()).unwrap();
        let ((frozen, pid), mut unit) = LocalSlot::start(&src, wedge, grant.limits, || {
            let stopped = fixture("printf dirty > source; echo $$; kill -STOP $$");
            let pid = stopped.1;
            Ok((stopped, pid))
        })
        .unwrap();
        #[cfg(target_os = "linux")]
        let frozen_sample = wait_for("stopped group", || {
            tree_progress(pid).filter(|s| s.blocked != 0)
        });
        #[cfg(not(target_os = "linux"))]
        let frozen_sample = Progress {
            blocked: 1,
            ..Progress::default()
        };
        let before = tree_progress(running).unwrap_or_default();
        let mut busy = Stall::default();
        let mut stopped = Stall::default();
        let policy = grant.limits;
        assert_eq!(busy.observe(0, Some(before), policy), None);
        assert_eq!(stopped.observe(0, Some(frozen_sample), policy), None);
        #[cfg(not(target_os = "linux"))]
        let after = Progress {
            cpu_ticks: 100,
            ..before
        };
        #[cfg(target_os = "linux")]
        let after = wait_for("compile consumed CPU", || {
            tree_progress(running).filter(|s| s.cpu_ticks > before.cpu_ticks)
        });
        assert_eq!(busy.observe(2 * policy.zero_ms, Some(after), policy), None);
        let action = stopped
            .observe(policy.zero_ms, Some(frozen_sample), policy)
            .unwrap();
        let archive = unit.rescue_path();
        let report = unit
            .recover(
                action,
                frozen_sample,
                |path| {
                    checkpoint_worktree(&src, &[], path)?;
                    work.checkpoint()
                },
                || {
                    let saved = Command::new("/usr/bin/tar")
                        .arg("-xOf")
                        .arg(&archive)
                        .arg("./source")
                        .output()
                        .unwrap();
                    assert!(saved.status.success());
                    assert_eq!(saved.stdout, b"dirty");
                    crate::outside::native_stop::signal_group(pid, libc::SIGKILL)
                },
            )
            .unwrap();
        assert!(report.terminated && report.message.contains("checkpointed"));
        std::fs::remove_file(archive).unwrap();
        assert_eq!(
            unit.slot.recovery,
            [
                RecoveryStep::Inspect,
                RecoveryStep::Checkpoint,
                RecoveryStep::Terminate
            ]
        );
        assert!(!frozen.ended().status.success());
        unit.reaped().unwrap();
        std::fs::write(src.join("done"), b"").unwrap();
        assert!(active.ended().status.success());
        assert_eq!(work.metadata().state, core_store::WorkspaceState::Dirty);
        drop(work);
        assert!(
            pool.build_full()
                .unwrap()
                .iter()
                .any(|p| matches!(p, Pressure::RescueAck(slot, _) if *slot == workspace))
        );
        assert_eq!(
            pool.restore(workspace).unwrap()["source"].as_deref(),
            Some(b"dirty".as_slice())
        );
    }

    #[test]
    fn p30_stale_home_or_executor_token_blocked_by_d7_fence_before_dispatch_or_purchase() {
        let starts = Arc::new(Starts::default());
        let mut vault = starts.vault();
        vault.put_setting(keys::FUNDING_MAX_NEW_SPEND, Setting::Int(7));
        let disk = Machine::new();
        let journal = Journal::init(disk.folder(), MachineId(id("local"))).unwrap();
        let machines = MachinePart::one_machine(id("issuer"));
        let issuer = ThisMachine {
            machines: &machines,
            machine: machines.the_one_machine().unwrap(),
        };
        for supply in [Supply::Prepaid, Supply::Paid(id("confirmed"))] {
            let mut workers = Workers::offering(vec![capacity(supply)]);
            for cut in ["home", "executor", "fresh"] {
                let (p, grant) = starts.capture(&mut vault, cut);
                let job = compile(&p, StartKind::Scheduled);
                let (q, book) = reserved(job.order, issuer);
                let funding = Funding {
                    confirmed: &q,
                    book: &book,
                    issuer,
                };
                match cut {
                    "home" => vault.close(),
                    "executor" => workers.revoke_at_release = Some(p.cancellation()),
                    _ => workers.revoke_at_release = None,
                }
                let result =
                    journal.dispatch(&job, &grant, grant.decision(), Some(&funding), &workers, &p);
                if cut != "fresh" {
                    assert_eq!(result.unwrap_err().word, FENCED);
                    assert_eq!(workers.starts.load(Ordering::SeqCst), 0);
                    assert_eq!(workers.paid.load(Ordering::SeqCst), 0);
                    assert_eq!(core_line::read_line_count(&book, &q.line).unwrap().spent, 0);
                    if cut == "home" {
                        // The revoked permit still owns a Store handle until dropped.
                        drop(p);
                        vault.reopen();
                    }
                    continue;
                }
                let issued = result.unwrap();
                assert!(
                    matches!(issued.fence, DispatchFence::Presented { executor, .. } if executor == p.binding().executor)
                );
                assert_eq!(workers.starts.load(Ordering::SeqCst), 1);
                assert_eq!(
                    workers.paid.load(Ordering::SeqCst),
                    usize::from(matches!(supply, Supply::Paid(_)))
                );
                let ended = Workers {
                    state: Probe::EmptyClean,
                    ..Workers::offering(vec![])
                };
                journal.reconcile(job.order, &ended).unwrap();
            }
        }
    }

    #[test]
    fn p30_policy_choices_exercise_seed_authorized_override_and_unauthorized_attempt() {
        let starts = Arc::new(Starts::default());
        let mut vault = starts.vault();
        let disk = Machine::new();
        let journal = Journal::init(disk.folder(), MachineId(id("local"))).unwrap();
        let (seed, grant) = starts.capture(&mut vault, "seed");
        let job = compile(&seed, StartKind::Pack);
        let mut remote = capacity(Supply::Prepaid);
        remote.quota.ram = 20 << 30;
        let mut workers = Workers::offering(vec![remote.clone(), capacity(Supply::Home)]);
        let choose = |p: &SendPermit, g: &Admission, w: &Workers| {
            journal.dispatch(&compile(p, StartKind::Pack), g, g.decision(), None, w, p)
        };
        assert_eq!(grant.limits, Policy::default());
        let first = choose(&seed, &grant, &workers).unwrap();
        assert_eq!(first.placement.report.peer, id("local"));
        assert!(!first.placement.degraded && first.reservation.is_none());
        workers.state = Probe::EmptyClean;
        journal.reconcile(job.order, &workers).unwrap();
        workers.state = Probe::Running;
        workers.reports.truncate(1);
        workers.reports[0].measured = Moment(1);
        let (next, _) = starts.capture(&mut vault, "stale");
        assert_eq!(choose(&next, &grant, &workers).unwrap_err().word, STALE);
        let overrides = [
            (keys::ADMIT_STALE_POLICY, Setting::Text("degraded".into())),
            (keys::ADMIT_STALE_REPORT_MS, Setting::Int(20_000)),
            (
                keys::ADMIT_RANK_ORDER,
                Setting::Text("headroom_first".into()),
            ),
            (keys::ADMIT_MIN_DISK_HEADROOM_BYTES, Setting::Int(3 << 30)),
            (keys::ADMIT_MIN_RAM_HEADROOM_BYTES, Setting::Int(2 << 30)),
            (keys::FUNDING_MAX_NEW_SPEND, Setting::Int(12)),
            (keys::STALL_POLICY, Setting::Text("checkpoint_only".into())),
            (keys::STALL_ZERO_PROGRESS_MS, Setting::Int(70_000)),
        ];
        let seat = vault.let_in("worker", Some(log_place()));
        for (key, value) in &overrides {
            proofs_host::refused(vault.set(Some(seat.key), key.clone(), value.clone()));
        }
        let (_, unchanged) = starts.capture(&mut vault, "refused");
        assert_eq!(unchanged.limits, grant.limits);
        for (key, value) in overrides {
            vault.put_setting(key, value);
        }
        let (p, changed) = starts.capture(&mut vault, "changed");
        workers.reports.push(capacity(Supply::Home));
        let placed = choose(&p, &changed, &workers).unwrap();
        assert_eq!(placed.placement.report.peer, remote.peer);
        assert_eq!(placed.placement.report.slot, remote.slot);
        assert!(placed.placement.degraded);
        assert_eq!(placed.placement.age_ms, 99_999);
        let limits = placed.placement.limits;
        assert_eq!(
            limits,
            Policy {
                spend: 12,
                ram: 2 << 30,
                disk: 3 << 30,
                stale_ms: 20_000,
                stale: StalePolicy::Degraded,
                rank: Ranking::HeadroomFirst,
                zero_ms: 70_000,
                recovery: Recovery::CheckpointOnly
            }
        );
        let mut stall = Stall::default();
        let sample = Some(Progress {
            blocked: 1,
            ..Progress::default()
        });
        assert_eq!(stall.observe(1, sample, limits), None);
        assert_eq!(
            stall.observe(70_001, sample, limits),
            Some(Recovery::CheckpointOnly)
        );
        workers.state = Probe::EmptyClean;
        journal.reconcile(p.binding().slot, &workers).unwrap();
        workers.state = Probe::Running;
        let (retry, now) = starts.capture(&mut vault, "retry");
        let job = compile(&retry, StartKind::Pack);
        let attempt = |d| journal.dispatch(&job, &now, d, None, &workers, &retry);
        for limits in [
            Policy {
                spend: 13,
                ..limits
            },
            Policy { ram: 0, ..limits },
            Policy { disk: 0, ..limits },
            Policy {
                stale_ms: 30_000,
                ..limits
            },
            Policy {
                rank: Ranking::WarmFirst,
                ..limits
            },
            Policy {
                recovery: Recovery::InspectCheckpointTerminate,
                ..limits
            },
            Policy {
                zero_ms: 10_000,
                ..limits
            },
        ] {
            assert_eq!(
                attempt(crate::pool::booking::Decision {
                    limits,
                    ..now.decision()
                })
                .unwrap_err()
                .word,
                QUEUED
            );
        }
        let mut d = now.decision();
        d.concurrency += 1;
        assert_eq!(attempt(d).unwrap_err().word, QUEUED);
        d.concurrency = 3;
        d.limits.spend = 0;
        d.limits.disk += 1 << 30;
        d.prefer = Some(id("stranger"));
        assert_eq!(attempt(d).unwrap_err().word, QUEUED);
        assert_eq!(workers.starts.load(Ordering::SeqCst), 2);
        d.prefer = Some(id("local"));
        let actual = attempt(d).unwrap();
        assert_eq!(actual.placement.report.peer, id("local"));
        assert_eq!(actual.placement.limits, d.limits);
        assert_eq!(actual.placement.concurrency, 3);
        assert!(!actual.placement.degraded && actual.reservation.is_none());
    }
}
