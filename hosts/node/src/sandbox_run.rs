//! The sandbox runner's run of one command behind the fence (M3 piece 4): the host admits the Landlock fence with
//! the run's own folder ([`Fence::landlock_run`]), starts its own build behind it as a guest's runner
//! ([`ChildPolicy::Guest`], `sandbox-guest`), and asks it, as one message on the pipe, to run one program of the run's
//! folder there. The receipt is the command's exit and the last line it wrote.
//!
//! What the command behind the fence reaches (`child/linux.rs` says the rest): it reads and runs beneath the
//! readable folders of the system ([`READABLE`]) and its run's folder, and writes beneath the run's folder alone; a
//! write anywhere else is refused (Landlock: `EACCES`), and so is every socket (the system-call filter: `ENOSYS`), in a
//! network namespace of its own. A host where the fence is not proved runs nothing: the run is refused
//! [`crate::child::FENCE_NOT_PROVED`], never run bare, and so is a run asked behind the process fence, which confines nothing.
//!
//!   host-node sandbox-run [--fence process] <run folder> <program in it> [<args>...]
//!   host-node sandbox-run --sh [--plain] [--keep <n>] [--admit <set>] [--carry <words>] <run folder> <command line> [<NAME=value>...]
//!
//! One line of JSON: `{"fence", "command", "exit", "last"}`; exit 0 when the command ran (whatever its own exit),
//! 3 with the refusal's word when nothing ran, 2 for a usage.
//!
//! THE SHELL MODE (row program-run-fenced): `--sh` runs one command line with the system's `sh -c` behind the same
//! fence, the run's folder its working folder (a worktree: `program.run` of a seat, and the landing's done command on
//! the merged tree), in the environment pairs given and no other (`PATH` is the system's when no pair names it). Its
//! JSON adds the last `<n>` lines (20 by default) of the command's output and of its error output: `"out"`, `"err"`.
//! With `--plain` it prints those lines themselves, the output's to its output and the error's to its error, and
//! exits with the command's own exit (128 and the signal for a signal); a refusal is one line `<word>: <why>`, exit 3.
//!
//! THE ADMITTED SET (row fence-carries-real-done-command): `--admit <set>` widens the fence of the shell mode by what
//! the Owner admitted (the Setting `program.run.admit` at the table's place, never the seat's): words apart by blanks,
//! `read:<folder>` (read and run beneath it: the toolchain, cargo's home), `write:<folder>` (write beneath it too: a
//! target), `tmp:<folder>` (written too, and the run's own `/tmp`: a scratch folder) and `sockets:local` (sockets of the local family; the network namespace stays its own
//! and its loopback down, so no network is reached). Any admitted set also lets the command make, rename and remove
//! files and folders (Landlock holds every write beneath the run's folder and the written ones alone) and read and
//! write the null, zero and random devices; its budget is a build's (1024 processes, 64 GiB of address space each,
//! 4096 descriptors). The JSON names the set as `"admitted"` (empty: none). A word of another form is a usage.
//!
//! THE SEAT'S CARRIAGE (row seat-sandbox-green-behind-fence; q69, direction 4): `--carry <words>` is what the host's
//! process port gives every seat's `program.run`, a fixed set the program makes and never the seat's request: `git`
//! (the git folder its worktree commits into: read, and written in the worktree's own entry there, its objects, refs
//! and logs, so a commit from the run works; hooks and config stay read-only), `door:<socket>` (the seats' side of the
//! door, that one socket alone, and this program to speak through it) and `key:<folder>` (the seat's own key folder,
//! read). The fence is the wide one with sockets of the local family alone (the run's network namespace stays its own,
//! with a loopback that is down), beside any admitted set; its budget a build's. The JSON names it as `"carried"`.
//! Row fence-runs-toolchain-and-seat-scratch (TEAM4-07): `tool:<path>` (a part of the installed toolchain the run is
//! given, a folder or a file: read and run, never written) and `tmp:<folder>` (the seat's own scratch: written, and the
//! run's own `/tmp`, so a command that makes its temp folder there finds it). A command that ends with an exit other
//! than 0 after an access was refused gets one more last line of output, `host.fence.refused: <the first such line of
//! its error output>`: the receipt names the first path and access refused, not the cleanup error after it.

#[cfg(not(target_os = "macos"))]
use crate::child::LANDLOCK_RUN_FENCE;
#[cfg(target_os = "macos")]
use crate::child::SEATBELT_RUN_FENCE;
use crate::child::{
    ChildBudget, ChildPolicy, ChildSpec, Fence, FenceRecord, PROCESS_FENCE, PinnedBuild, Supervisor,
};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_pack::organ::{FRAME_HEADER, frames};
use core_pack_api::ContentHash;
use serde_json::json;
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The folders of the system a command behind the fence reads and runs from (its programs and their libraries).
pub const READABLE: [&str; 3] = ["/usr", "/lib", "/lib64"];
/// The Setting a refusal for the run's budget names.
pub const RUN_BUDGET: Name = Name::new("host.sandbox_run.budget");
/// The name a command may have: a file of the run's folder, named plainly.
pub const COMMAND_NOT_IN_RUN: Name = Name::new("host.sandbox_command_not_in_run");
/// The bytes of a frame and of the receipt.
const FRAME_BYTES: u32 = 1 << 16;

/// The bounds of the run: ten minutes for the command, a receipt of 64 KiB, 4 GiB of address space in each process
/// and 64 processes and threads at once.
fn budget() -> ChildBudget {
    ChildBudget { step: Duration::from_secs(600), answer_bytes: 1 << 16, frame_bytes: FRAME_BYTES, memory_bytes: 4 << 30, processes: 64, descriptors: 256, setting: RUN_BUDGET }
}

/// The system's readable folders, each once (a link such as `/lib` to `/usr/lib` is no folder of its own).
pub(crate) fn readable() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    const FOLDERS: &[&str] = &[
        "/usr",
        "/bin",
        "/sbin",
        "/System/Library",
        "/System/Volumes/Preboot/Cryptexes",
        "/Library/Apple",
    ];
    #[cfg(not(target_os = "macos"))]
    const FOLDERS: &[&str] = &READABLE;
    let mut roots: Vec<PathBuf> = Vec::new();
    for folder in FOLDERS {
        let Ok(real) = std::fs::canonicalize(folder) else { continue };
        if !roots.iter().any(|root| real.starts_with(root)) {
            roots.push(real);
        }
    }
    roots
}

fn refused(refusal: &Refusal) -> ExitCode {
    println!("{}", json!({"refused": refusal.word.as_str(), "why": refusal.why}));
    eprintln!("{}: {}", refusal.word, refusal.why);
    ExitCode::from(3)
}

/// The bounds of a command line of the shell mode: the run's own, with no deadline of its own (a done command takes
/// what it takes; a day is the bound of the step) and room for its kept lines.
fn shell_budget() -> ChildBudget {
    ChildBudget { step: Duration::from_secs(24 * 3600), answer_bytes: 1 << 20, ..budget() }
}

/// The longest kept line of the shell mode, in characters.
const LINE_CHARS: usize = 4000;

/// What `--sh` asks: print plainly, how many last lines to keep, the run's folder, the line and its pairs.
struct Shell<'a> {
    plain: bool,
    keep: usize,
    run: &'a str,
    line: &'a str,
    pairs: &'a [&'a str],
    admit: Admitted,
    carry: Carriage,
    host_fd: Option<libc::c_int>,
}

/// THE SEAT'S CARRIAGE (row seat-sandbox-green-behind-fence; q69, direction 4): what the fence of a seat's run carries
/// for every seat, given by the host's process port: the git folder its worktree commits into, the seats' side of the
/// door with this program to speak through it, and the seat's own key folder to read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carriage {
    pub git: bool,
    pub doors: Vec<PathBuf>,
    pub keys: Vec<PathBuf>,
    /// The parts of the installed toolchain the run is given (row fence-runs-toolchain-and-seat-scratch): read and run.
    pub tools: Vec<PathBuf>,
    /// The seat's own scratch: written, and the run's own /tmp.
    pub scratch: Option<PathBuf>,
}

impl Carriage {
    /// The carriage from its words: `git`, `door:<socket>`, `key:<folder>`, `tool:<path>`, `tmp:<folder>` (absolute,
    /// one `tmp:` at most), apart by blanks; none for any other word.
    pub fn parse(text: &str) -> Option<Carriage> {
        let mut carry = Carriage::default();
        for word in text.split_whitespace() {
            match word.split_once(':') {
                None if word == "git" => carry.git = true,
                Some(("door", at)) if at.starts_with('/') => carry.doors.push(PathBuf::from(at)),
                Some(("key", at)) if at.starts_with('/') => carry.keys.push(PathBuf::from(at)),
                Some(("tool", at)) if at.starts_with('/') => carry.tools.push(PathBuf::from(at)),
                Some(("tmp", at)) if at.starts_with('/') && carry.scratch.is_none() => carry.scratch = Some(PathBuf::from(at)),
                _ => return None,
            }
        }
        Some(carry)
    }

    pub fn is_empty(&self) -> bool {
        !self.git && self.doors.is_empty() && self.keys.is_empty() && self.tools.is_empty() && self.scratch.is_none()
    }
}

/// The git folder the worktree `run` commits into, read by the host before the fence: (what is read, what is
/// written, its name for the receipt); none when the run's folder is no git tree or its git folder lies inside it.
fn git_folder(run: &Path) -> Option<(PathBuf, Vec<PathBuf>, String)> {
    let output = std::process::Command::new("git")
        .args(["rev-parse", "--path-format=absolute", "--git-dir", "--git-common-dir"])
        .current_dir(run)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let text = String::from_utf8(output.stdout).ok()?;
    let mut lines = text.lines().map(|l| std::fs::canonicalize(l.trim()));
    let (own, common) = (lines.next()?.ok()?, lines.next()?.ok()?);
    if own.starts_with(run) && common.starts_with(run) {
        return None;
    }
    // the worktree's own entry, the objects, refs and logs are written; the rest of the git folder (its config,
    // its hooks) is read alone. A tree whose own entry is the git folder itself (a repository's own tree) writes it.
    let mut writes = vec![own.clone()];
    if own != common {
        writes.extend(["objects", "refs", "logs"].iter().map(|part| common.join(part)).filter(|p| p.is_dir()));
    }
    let name = format!("git:{}", common.display());
    Some((common, writes, name))
}

/// What the Owner admitted beyond the fence of a run (row fence-carries-real-done-command): folders to read, folders to
/// write, and sockets of the local family.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Admitted {
    pub reads: Vec<PathBuf>,
    pub writes: Vec<PathBuf>,
    pub sockets: bool,
    /// The scratch folder that is the run's own /tmp (written beneath, as a `write:` one).
    pub tmp: Option<PathBuf>,
}

impl Admitted {
    /// The set from its text: `read:<folder>`, `write:<folder>` (absolute) and `sockets:local`, apart by blanks; none
    /// for any other word.
    pub fn parse(text: &str) -> Option<Admitted> {
        let mut set = Admitted::default();
        for word in text.split_whitespace() {
            match word.split_once(':') {
                Some(("read", folder)) if folder.starts_with('/') => set.reads.push(PathBuf::from(folder)),
                Some(("write", folder)) if folder.starts_with('/') => set.writes.push(PathBuf::from(folder)),
                Some(("sockets", "local")) => set.sockets = true,
                Some(("tmp", folder)) if folder.starts_with('/') && set.tmp.is_none() => set.tmp = Some(PathBuf::from(folder)),
                _ => return None,
            }
        }
        Some(set)
    }

    pub fn is_empty(&self) -> bool {
        self.reads.is_empty() && self.writes.is_empty() && !self.sockets && self.tmp.is_none()
    }

    /// The set as its words, in one line: what the receipt names.
    pub fn text(&self) -> String {
        let reads = self.reads.iter().map(|f| format!("read:{}", f.display()));
        let writes = self.writes.iter().map(|f| format!("write:{}", f.display()));
        let tmp = self.tmp.iter().map(|f| format!("tmp:{}", f.display()));
        reads.chain(writes).chain(tmp).chain(self.sockets.then(|| "sockets:local".to_string())).collect::<Vec<_>>().join(" ")
    }
}

/// The budget of a run the Owner widened: a build's (a compiler's threads, its address space and its files).
fn admitted_budget() -> ChildBudget {
    ChildBudget { memory_bytes: 64 << 30, processes: 1024, descriptors: 4096, ..shell_budget() }
}

fn parse_host_fd_arg(value: &str) -> Option<libc::c_int> {
    let fd: libc::c_int = value.parse().ok()?;
    (fd == libc::STDIN_FILENO || fd >= 3).then_some(fd)
}

fn shell_args<'a>(rest: &'a [&'a str], initial_host_fd: Option<libc::c_int>) -> Option<Shell<'a>> {
    let mut shell = Shell {
        plain: false,
        keep: 20,
        run: "",
        line: "",
        pairs: &[],
        admit: Admitted::default(),
        carry: Carriage::default(),
        host_fd: initial_host_fd,
    };
    let mut rest = rest;
    loop {
        match rest {
            ["--plain", more @ ..] => {
                shell.plain = true;
                rest = more;
            }
            ["--admit", set, more @ ..] => {
                shell.admit = Admitted::parse(set)?;
                rest = more;
            }
            ["--carry", words, more @ ..] => {
                shell.carry = Carriage::parse(words)?;
                rest = more;
            }
            ["--keep", n, more @ ..] => {
                shell.keep = n.parse().ok()?;
                rest = more;
            }
            ["--host-fd", fd, more @ ..] => {
                if shell.host_fd.is_some() {
                    return None;
                }
                shell.host_fd = Some(parse_host_fd_arg(fd)?);
                rest = more;
            }
            [run, line, pairs @ ..] => {
                shell.run = run;
                shell.line = line;
                shell.pairs = pairs;
                return pairs.iter().all(|p| p.split_once('=').is_some_and(|(name, _)| !name.is_empty() && !name.contains('\0'))).then_some(shell);
            }
            _ => return None,
        }
    }
}

/// The receipt of one command line behind the fence: the fence's name, the exit (none: a signal, or not run), the last
/// line, and the last lines of each output.
#[derive(Clone, Debug)]
pub struct ShellReceipt {
    pub fence: Name,
    pub exit: Option<i32>,
    pub signal: Option<String>,
    pub last: String,
    pub out: Vec<String>,
    pub err: Vec<String>,
    /// The admitted set it ran with, as its words (empty: none).
    pub admitted: String,
    /// What the fence carried for a seat (row seat-sandbox-green-behind-fence), as its words; empty: nothing.
    pub carried: String,
    /// Visible fence posture record (carries `host.fence.unproven` if a macOS fence could not be proved).
    pub fence_record: FenceRecord,
}

/// Runs one command line with `sh -c` behind the Landlock fence with `run` as the run's folder, in the pairs given;
/// refused [`crate::child::FENCE_NOT_PROVED`] where the fence is not proved here: never run bare.
/// With an admitted set ([`Admitted`]), the fence is widened by it, as the Owner set it.
pub fn fenced_shell(run: &Path, line: &str, pairs: &[&str], keep: usize, admit: &Admitted) -> Result<ShellReceipt, Refusal> {
    fenced_shell_carrying(run, line, pairs, keep, admit, &Carriage::default())
}

mod kill_guard {
    use std::collections::{BTreeMap, BTreeSet};

    /// Process start timestamp used to guard against PID and PGID reuse.
    ///
    /// On macOS this holds `(pbi_start_tvsec, pbi_start_tvusec)` from `proc_bsdinfo`.
    /// On Linux this holds `(0, starttime_ticks)` from `/proc/<pid>/stat` field 22.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub(crate) struct ProcStartTime {
        pub sec: u64,
        pub usec: u64,
    }

    impl ProcStartTime {
        pub(crate) const ZERO: Self = Self { sec: 0, usec: 0 };
    }

    /// Snapshot of a process observed during descendant tree discovery.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct ObservedProc {
        pub pid: i32,
        pub ppid: i32,
        pub pgid: i32,
        pub start: ProcStartTime,
        pub zombie: bool,
    }

    /// Immutable exclusion boundary for a supervised run: PIDs, PGIDs, and start times that
    /// descendant teardown may NEVER signal.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct KillBoundary {
        pub self_pid: i32,
        pub self_pgid: i32,
        pub host_pid: Option<i32>,
        pub host_pgid: Option<i32>,
        pub run_start: ProcStartTime,
    }

    impl KillBoundary {
        pub(crate) fn current_with_start(run_start: ProcStartTime) -> Self {
            #[allow(unsafe_code)]
            // SAFETY: POSIX `getpid`, `getpgrp`, and `getppid` take no pointers.
            let (self_pid, self_pgid, raw_ppid) =
                unsafe { (libc::getpid(), libc::getpgrp(), libc::getppid()) };
            let host_pid = (raw_ppid > 1 && raw_ppid != self_pid).then_some(raw_ppid);
            let host_pgid = host_pid.and_then(|ppid| {
                #[allow(unsafe_code)]
                // SAFETY: POSIX `getpgid` takes only a scalar `pid_t`.
                let pg = unsafe { libc::getpgid(ppid) };
                (pg > 1).then_some(pg)
            });
            Self {
                self_pid,
                self_pgid,
                host_pid,
                host_pgid,
                run_start,
            }
        }

        pub(crate) fn is_pid_allowed(&self, pid: i32) -> bool {
            pid > 1 && pid != self.self_pid && Some(pid) != self.host_pid
        }

        pub(crate) fn is_pgid_allowed(&self, pgid: i32) -> bool {
            pgid > 1
                && pgid != self.self_pgid
                && pgid != self.self_pid
                && Some(pgid) != self.host_pgid
                && Some(pgid) != self.host_pid
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    enum TargetKind {
        /// Process group (`libc::kill(-pgid, sig)`), ordered before individual PIDs so groups are
        /// signaled atomically first.
        Pgid(i32),
        /// Individual verified process (`libc::kill(pid, sig)`).
        Pid(i32),
    }

    /// Type-enforced safe signal target.
    ///
    /// Can only be constructed through [`SafeKillTarget::pid`] or [`SafeKillTarget::pgid`] against
    /// a [`KillBoundary`]. Makes constructing `kill(-1, ...)`, `kill(0, ...)`, `kill(1, ...)`, or
    /// targeting `self`/`host` PIDs or PGIDs impossible by construction.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub(crate) struct SafeKillTarget(TargetKind);

    impl SafeKillTarget {
        pub(crate) fn pid(boundary: &KillBoundary, info: ObservedProc) -> Option<Self> {
            if !boundary.is_pid_allowed(info.pid) || info.start < boundary.run_start {
                return None;
            }
            Some(Self(TargetKind::Pid(info.pid)))
        }

        pub(crate) fn pgid(boundary: &KillBoundary, pgid: i32) -> Option<Self> {
            if !boundary.is_pgid_allowed(pgid) {
                return None;
            }
            Some(Self(TargetKind::Pgid(pgid)))
        }

        /// Exact `pid_t` argument for `libc::kill(arg, sig)`.
        /// Guaranteed NEVER to return `-1`, `0`, or `1`.
        pub(crate) fn raw_kill_arg(self) -> libc::pid_t {
            match self.0 {
                TargetKind::Pgid(pgid) => {
                    debug_assert!(pgid > 1);
                    -(pgid as libc::pid_t)
                }
                TargetKind::Pid(pid) => {
                    debug_assert!(pid > 1);
                    pid as libc::pid_t
                }
            }
        }
    }

    /// Sends `sig` to a boundary-validated [`SafeKillTarget`]. Never calls `kill(-1, ...)`.
    pub(crate) fn send_safe_target(target: SafeKillTarget, sig: libc::c_int) {
        let arg = target.raw_kill_arg();
        if arg == -1 || arg == 0 || arg == 1 {
            return;
        }
        #[allow(unsafe_code)]
        // SAFETY: `target` was validated against `KillBoundary`; `arg` is strictly `> 1` or `< -1`.
        unsafe {
            let _ = libc::kill(arg, sig);
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct TrackedEntry {
        start: ProcStartTime,
        pgid: i32,
    }

    /// Pure tracked descendant set (PIDs with recorded start times, plus external descendant PGIDs).
    #[derive(Debug)]
    pub(crate) struct DescendantState {
        boundary: KillBoundary,
        tracked: BTreeMap<i32, TrackedEntry>,
        pgids: BTreeSet<i32>,
    }

    impl DescendantState {
        pub(crate) fn new(boundary: KillBoundary) -> Self {
            Self {
                boundary,
                tracked: BTreeMap::new(),
                pgids: BTreeSet::new(),
            }
        }

        pub(crate) fn boundary(&self) -> KillBoundary {
            self.boundary
        }

        /// Records a discovered descendant if allowed by [`KillBoundary`] and `start >= run_start`.
        /// Returns `true` if this PID incarnation was newly recorded.
        pub(crate) fn observe(&mut self, info: ObservedProc) -> bool {
            if !self.boundary.is_pid_allowed(info.pid) || info.start < self.boundary.run_start {
                return false;
            }
            if self.boundary.is_pgid_allowed(info.pgid) {
                self.pgids.insert(info.pgid);
            }
            match self.tracked.get_mut(&info.pid) {
                Some(existing) if existing.start == info.start => {
                    existing.pgid = info.pgid;
                    false
                }
                _ => {
                    self.tracked.insert(
                        info.pid,
                        TrackedEntry {
                            start: info.start,
                            pgid: info.pgid,
                        },
                    );
                    true
                }
            }
        }

        #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
        pub(crate) fn observe_pgid(&mut self, pgid: i32) {
            if self.boundary.is_pgid_allowed(pgid) {
                self.pgids.insert(pgid);
            }
        }

        #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
        pub(crate) fn contains_pid(&self, pid: i32) -> bool {
            self.tracked.contains_key(&pid)
        }

        pub(crate) fn tracked_pids(&self) -> Vec<i32> {
            self.tracked.keys().copied().collect()
        }

        pub(crate) fn tracked_pgids(&self) -> Vec<i32> {
            self.pgids.iter().copied().collect()
        }

        /// Re-verifies every tracked PID and PGID against live process state and produces the
        /// deduplicated, ordered list of [`SafeKillTarget`]s (PGIDs first, then individual PIDs).
        ///
        /// Guards against PID reuse (`live.start != entry.start` or `live.start < run_start`) and
        /// PGID reuse (never signals `-pgid` if any member is protected or older than `run_start`).
        pub(crate) fn plan_targets(
            &mut self,
            query_proc: impl Fn(i32) -> Option<ObservedProc>,
            query_pgrp_members: impl Fn(i32) -> Option<Vec<ObservedProc>>,
        ) -> Vec<SafeKillTarget> {
            let mut targets = BTreeSet::new();
            let mut live_pgids_from_pids = BTreeSet::new();
            let mut dead_or_reused = Vec::new();
            let mut reused_pids = BTreeSet::new();
            let mut newly_seen_pgids = Vec::new();

            for (&pid, entry) in &mut self.tracked {
                let Some(live) = query_proc(pid) else {
                    dead_or_reused.push(pid);
                    continue;
                };
                if live.start != entry.start || live.start < self.boundary.run_start {
                    dead_or_reused.push(pid);
                    reused_pids.insert(pid);
                    continue;
                }
                entry.pgid = live.pgid;
                if self.boundary.is_pgid_allowed(live.pgid) {
                    newly_seen_pgids.push(live.pgid);
                }
                if !live.zombie {
                    if self.boundary.is_pgid_allowed(live.pgid) {
                        live_pgids_from_pids.insert(live.pgid);
                    }
                    if let Some(target) = SafeKillTarget::pid(&self.boundary, live) {
                        targets.insert(target);
                    }
                }
            }
            for pid in dead_or_reused {
                self.tracked.remove(&pid);
            }
            for pgid in newly_seen_pgids {
                self.pgids.insert(pgid);
            }

            let mut drop_pgids = Vec::new();
            let mut discovered_members = Vec::new();
            let candidate_pgids: Vec<i32> = self.pgids.iter().copied().collect();
            for pgid in candidate_pgids {
                if reused_pids.contains(&pgid) {
                    drop_pgids.push(pgid);
                    continue;
                }
                let Some(pgid_target) = SafeKillTarget::pgid(&self.boundary, pgid) else {
                    drop_pgids.push(pgid);
                    continue;
                };
                match query_pgrp_members(pgid) {
                    Some(members) => {
                        if members.is_empty() {
                            if !live_pgids_from_pids.contains(&pgid) {
                                drop_pgids.push(pgid);
                            }
                            continue;
                        }
                        let all_safe = members.iter().all(|m| {
                            !reused_pids.contains(&m.pid)
                                && self.boundary.is_pid_allowed(m.pid)
                                && m.start >= self.boundary.run_start
                        });
                        if !all_safe {
                            drop_pgids.push(pgid);
                            continue;
                        }
                        let mut any_live = false;
                        for member in members {
                            if !member.zombie {
                                any_live = true;
                                if let Some(target) = SafeKillTarget::pid(&self.boundary, member) {
                                    targets.insert(target);
                                }
                            }
                            discovered_members.push(member);
                        }
                        if any_live {
                            targets.insert(pgid_target);
                        }
                    }
                    None => {
                        if live_pgids_from_pids.contains(&pgid) {
                            targets.insert(pgid_target);
                        }
                    }
                }
            }
            for pgid in drop_pgids {
                self.pgids.remove(&pgid);
            }
            for member in discovered_members {
                let _ = self.observe(member);
            }

            targets.into_iter().collect()
        }
    }
}

pub(crate) use kill_guard::{
    DescendantState, KillBoundary, ObservedProc, ProcStartTime, SafeKillTarget, send_safe_target,
};

/// Parses a Darwin `KERN_PROCARGS2` buffer and checks whether its environment section contains an
/// exact `KEY=VALUE` byte slice (ignoring `exec_path` and `argv` entries).
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn kern_procargs2_has_env(buf: &[u8], expected_entry: &[u8]) -> bool {
    if buf.len() < 4 || expected_entry.is_empty() {
        return false;
    }
    let argc = i32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]);
    if argc < 0 {
        return false;
    }
    let mut i = 4usize;
    while i < buf.len() && buf[i] != 0 {
        i += 1;
    }
    while i < buf.len() && buf[i] == 0 {
        i += 1;
    }
    for _ in 0..argc {
        if i >= buf.len() {
            return false;
        }
        while i < buf.len() && buf[i] != 0 {
            i += 1;
        }
        if i >= buf.len() {
            return false;
        }
        i += 1;
    }
    while i < buf.len() {
        let start = i;
        while i < buf.len() && buf[i] != 0 {
            i += 1;
        }
        let entry = &buf[start..i];
        if entry.is_empty() {
            break;
        }
        if entry == expected_entry {
            return true;
        }
        if i < buf.len() {
            i += 1;
        }
    }
    false
}

/// Parses Linux `/proc/<pid>/stat` safely even when `comm` contains spaces or parentheses.
#[cfg_attr(all(target_os = "macos", not(test)), allow(dead_code))]
fn parse_linux_proc_stat(pid: i32, content: &str) -> Option<ObservedProc> {
    let (_, rest) = content.rsplit_once(") ")?;
    let mut fields = rest.split_whitespace();
    let state = fields.next()?;
    let ppid = fields.next()?.parse::<i32>().ok()?;
    let pgid = fields.next()?.parse::<i32>().ok()?;
    let starttime = fields.nth(16)?.parse::<u64>().ok()?;
    Some(ObservedProc {
        pid,
        ppid,
        pgid,
        start: ProcStartTime {
            sec: 0,
            usec: starttime,
        },
        zombie: state.starts_with('Z') || state.starts_with('X'),
    })
}

#[cfg(target_os = "macos")]
const DARWIN_SZOMB: u32 = 5;

#[cfg(target_os = "macos")]
fn query_proc_macos_with_uid(pid: i32) -> Option<(ObservedProc, libc::uid_t)> {
    if pid <= 1 {
        return None;
    }
    let expected = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    #[allow(unsafe_code)]
    // SAFETY: `proc_bsdinfo` is a plain C struct; `proc_pidinfo` populates it when returning `expected`.
    let (rc, info) = unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let rc = libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            (&raw mut info).cast::<libc::c_void>(),
            expected,
        );
        (rc, info)
    };
    if rc != expected {
        return None;
    }
    Some((
        ObservedProc {
            pid: info.pbi_pid as i32,
            ppid: info.pbi_ppid as i32,
            pgid: info.pbi_pgid as i32,
            start: ProcStartTime {
                sec: info.pbi_start_tvsec,
                usec: info.pbi_start_tvusec,
            },
            zombie: info.pbi_status == DARWIN_SZOMB,
        },
        info.pbi_uid,
    ))
}

#[cfg(target_os = "macos")]
pub(crate) fn query_proc_macos(pid: i32) -> Option<ObservedProc> {
    query_proc_macos_with_uid(pid).map(|(proc_info, _)| proc_info)
}

#[cfg(target_os = "macos")]
pub(crate) fn macos_list_child_pids(ppid: i32) -> Option<Vec<i32>> {
    if ppid <= 0 {
        return Some(Vec::new());
    }
    let mut cap = 64usize;
    loop {
        let mut buf = vec![0 as libc::pid_t; cap];
        let byte_len = (buf.len() * size_of::<libc::pid_t>()) as libc::c_int;
        #[allow(unsafe_code)]
        // SAFETY: `buf` is a live writable `pid_t` buffer of `byte_len` bytes.
        let rc = unsafe {
            libc::proc_listchildpids(ppid as libc::pid_t, buf.as_mut_ptr().cast(), byte_len)
        };
        if rc < 0 {
            return None;
        }
        let count = (rc as usize).min(buf.len());
        if count >= buf.len() && cap < 16384 {
            cap *= 2;
            continue;
        }
        return Some(buf[..count].iter().copied().filter(|&p| p > 1).collect());
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn macos_list_pgrp_pids(pgid: i32) -> Option<Vec<i32>> {
    if pgid <= 1 {
        return Some(Vec::new());
    }
    let mut cap = 64usize;
    loop {
        let mut buf = vec![0 as libc::pid_t; cap];
        let byte_len = (buf.len() * size_of::<libc::pid_t>()) as libc::c_int;
        #[allow(unsafe_code)]
        // SAFETY: `buf` is a live writable `pid_t` buffer of `byte_len` bytes.
        let rc = unsafe {
            libc::proc_listpgrppids(pgid as libc::pid_t, buf.as_mut_ptr().cast(), byte_len)
        };
        if rc < 0 {
            return None;
        }
        let count = (rc as usize).min(buf.len());
        if count >= buf.len() && cap < 16384 {
            cap *= 2;
            continue;
        }
        return Some(buf[..count].iter().copied().filter(|&p| p > 1).collect());
    }
}

#[cfg(target_os = "macos")]
fn macos_list_all_pids() -> Option<Vec<i32>> {
    #[allow(unsafe_code)]
    // SAFETY: `proc_listallpids(NULL, 0)` queries the current process count without writing.
    let est = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if est < 0 {
        return None;
    }
    let mut cap = (est as usize).saturating_add(128).clamp(128, 65536);
    loop {
        let mut buf = vec![0 as libc::pid_t; cap];
        let byte_len = (buf.len() * size_of::<libc::pid_t>()) as libc::c_int;
        #[allow(unsafe_code)]
        // SAFETY: `buf` is a live writable `pid_t` buffer of `byte_len` bytes.
        let rc = unsafe { libc::proc_listallpids(buf.as_mut_ptr().cast(), byte_len) };
        if rc < 0 {
            return None;
        }
        let count = (rc as usize).min(buf.len());
        if count >= buf.len() && cap < 65536 {
            cap = (cap * 2).min(65536);
            continue;
        }
        return Some(buf[..count].iter().copied().filter(|&p| p > 1).collect());
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn macos_query_pgrp_members(pgid: i32) -> Option<Vec<ObservedProc>> {
    let pids = macos_list_pgrp_pids(pgid)?;
    let mut members = Vec::with_capacity(pids.len());
    for pid in pids {
        if let Some(info) = query_proc_macos(pid) {
            members.push(info);
            continue;
        }
        #[allow(unsafe_code)]
        // SAFETY: `kill(pid, 0)` probes existence without delivering a signal.
        let alive = unsafe { libc::kill(pid as libc::pid_t, 0) };
        let err = std::io::Error::last_os_error().raw_os_error();
        if alive == 0 || err == Some(libc::EPERM) {
            // Live process we cannot inspect (e.g. different UID/sandbox): emit an unsafe sentinel
            // so `plan_targets` never sends `-pgid` blindly across a reused PGID.
            members.push(ObservedProc {
                pid: 1,
                ppid: 0,
                pgid,
                start: ProcStartTime::ZERO,
                zombie: false,
            });
        }
    }
    Some(members)
}

/// Walks the macOS descendant tree from `roots`, all currently-tracked PIDs, and all tracked
/// PGIDs, recording newly discovered descendants and returning their PIDs.
#[cfg(target_os = "macos")]
pub(crate) fn macos_walk_descendants(roots: &[i32], state: &mut DescendantState) -> Vec<i32> {
    let mut queue: Vec<i32> = roots.iter().copied().filter(|&p| p > 1).collect();
    queue.extend(state.tracked_pids());
    for pgid in state.tracked_pgids() {
        if let Some(members) = macos_list_pgrp_pids(pgid) {
            for pid in members {
                if let Some(info) = query_proc_macos(pid) {
                    if state.observe(info) {
                        queue.push(pid);
                    }
                }
            }
        }
    }
    let mut visited = BTreeSet::new();
    let mut newly_found = Vec::new();
    while let Some(pid) = queue.pop() {
        if !visited.insert(pid) {
            continue;
        }
        if let Some(info) = query_proc_macos(pid) {
            if state.observe(info) {
                newly_found.push(pid);
            }
        }
        if let Some(children) = macos_list_child_pids(pid) {
            for child in children {
                if let Some(info) = query_proc_macos(child) {
                    if state.observe(info) {
                        newly_found.push(child);
                    }
                    queue.push(child);
                }
            }
        }
    }
    newly_found
}

#[cfg(target_os = "macos")]
fn macos_probe_same_sandbox_isolated(self_pid: i32) -> bool {
    #[allow(unsafe_code)]
    // SAFETY: `getppid` takes no pointers.
    let ppid = unsafe { libc::getppid() };
    ppid > 1 && query_proc_macos(ppid).is_none() && query_proc_macos(self_pid).is_some()
}

#[cfg(target_os = "macos")]
fn macos_scan_same_sandbox(state: &mut DescendantState, my_euid: libc::uid_t) -> Vec<i32> {
    let Some(all) = macos_list_all_pids() else {
        return Vec::new();
    };
    let mut newly_found = Vec::new();
    for pid in all {
        if !state.boundary().is_pid_allowed(pid) {
            continue;
        }
        if let Some((info, uid)) = query_proc_macos_with_uid(pid) {
            if uid == my_euid && state.observe(info) {
                newly_found.push(pid);
            }
        }
    }
    newly_found
}

#[cfg(target_os = "macos")]
fn macos_proc_has_env(pid: i32, expected_env: &[u8]) -> bool {
    if pid <= 1 {
        return false;
    }
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as libc::c_int];
    let mut size: libc::size_t = 0;
    #[allow(unsafe_code)]
    // SAFETY: `sysctl` with null `oldp` queries required buffer size for `KERN_PROCARGS2`.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            std::ptr::null_mut(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || size == 0 || size > (1 << 20) {
        return false;
    }
    let mut buf = vec![0u8; size];
    #[allow(unsafe_code)]
    // SAFETY: `buf` is a live writable buffer of `size` bytes.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            buf.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || size == 0 {
        return false;
    }
    let len = size.min(buf.len());
    kern_procargs2_has_env(&buf[..len], expected_env)
}

#[cfg(target_os = "macos")]
fn macos_scan_run_token(
    state: &mut DescendantState,
    my_euid: libc::uid_t,
    expected_env: &[u8],
) -> Vec<i32> {
    let Some(all) = macos_list_all_pids() else {
        return Vec::new();
    };
    let mut newly_found = Vec::new();
    for pid in all {
        if !state.boundary().is_pid_allowed(pid) || state.contains_pid(pid) {
            continue;
        }
        if let Some((info, uid)) = query_proc_macos_with_uid(pid) {
            if uid == my_euid
                && !info.zombie
                && info.start >= state.boundary().run_start
                && macos_proc_has_env(pid, expected_env)
                && state.observe(info)
            {
                newly_found.push(pid);
            }
        }
    }
    newly_found
}

#[cfg(target_os = "macos")]
fn is_pid_gone_or_zombie(pid: u32) -> bool {
    let Ok(pid_i32) = i32::try_from(pid) else {
        return true;
    };
    query_proc_macos(pid_i32).is_none_or(|info| info.zombie)
}

#[cfg(not(target_os = "macos"))]
fn query_proc_linux(pid: i32) -> Option<ObservedProc> {
    if pid <= 1 {
        return None;
    }
    let content = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_linux_proc_stat(pid, &content)
}

#[cfg(not(target_os = "macos"))]
fn linux_direct_children(pid: i32) -> Vec<i32> {
    let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
        return Vec::new();
    };
    let mut kids = Vec::new();
    for entry in tasks.flatten() {
        let Ok(text) = std::fs::read_to_string(entry.path().join("children")) else {
            continue;
        };
        kids.extend(
            text.split_whitespace()
                .filter_map(|w| w.parse::<i32>().ok())
                .filter(|&p| p > 1),
        );
    }
    kids
}

#[cfg(not(target_os = "macos"))]
fn linux_scan_proc_all() -> Option<Vec<ObservedProc>> {
    let entries = std::fs::read_dir("/proc").ok()?;
    let mut procs = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<i32>().ok())
            .filter(|&p| p > 1)
        else {
            continue;
        };
        if let Some(info) = query_proc_linux(pid) {
            procs.push(info);
        }
    }
    Some(procs)
}

#[cfg(not(target_os = "macos"))]
fn linux_walk_descendants(roots: &[i32], state: &mut DescendantState) -> Option<Vec<ObservedProc>> {
    let mut queue: Vec<i32> = roots.iter().copied().filter(|&p| p > 0).collect();
    queue.extend(state.tracked_pids());
    let mut visited = BTreeSet::new();
    while let Some(pid) = queue.pop() {
        if !visited.insert(pid) {
            continue;
        }
        if pid > 1
            && let Some(info) = query_proc_linux(pid)
        {
            let _ = state.observe(info);
        }
        for child in linux_direct_children(pid) {
            if let Some(info) = query_proc_linux(child) {
                let _ = state.observe(info);
                queue.push(child);
            }
        }
    }
    let snapshot = linux_scan_proc_all()?;
    let mut family: BTreeSet<i32> = roots.iter().copied().filter(|&p| p > 0).collect();
    family.extend(state.tracked_pids());
    let mut pgids: BTreeSet<i32> = state.tracked_pgids().into_iter().collect();
    loop {
        let mut progressed = false;
        for &proc_info in &snapshot {
            if family.contains(&proc_info.pid) {
                continue;
            }
            let by_parent = family.contains(&proc_info.ppid);
            let by_pgid = pgids.contains(&proc_info.pgid);
            if (by_parent || by_pgid)
                && proc_info.start >= state.boundary().run_start
                && state.boundary().is_pid_allowed(proc_info.pid)
            {
                let _ = state.observe(proc_info);
                family.insert(proc_info.pid);
                if state.boundary().is_pgid_allowed(proc_info.pgid) {
                    pgids.insert(proc_info.pgid);
                }
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    Some(snapshot)
}

#[cfg(not(target_os = "macos"))]
fn linux_reap_any_children() {
    loop {
        #[allow(unsafe_code)]
        // SAFETY: `waitpid(-1, NULL, WNOHANG)` is a non-blocking reap of exited subreaper children.
        let rc = unsafe { libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) };
        if rc <= 0 {
            break;
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn is_pid_gone_or_zombie(pid: u32) -> bool {
    let Ok(pid_i32) = i32::try_from(pid) else {
        return true;
    };
    query_proc_linux(pid_i32).is_none_or(|info| info.zombie)
}

static SIGNAL_PIPE_WR: AtomicI32 = AtomicI32::new(-1);
static CAUGHT_SIGNAL: AtomicI32 = AtomicI32::new(0);

const HANDLED_SIGNALS: [libc::c_int; 3] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP];

extern "C" fn handle_termination_signal(sig: libc::c_int) {
    let _ = CAUGHT_SIGNAL.compare_exchange(0, sig, Ordering::SeqCst, Ordering::SeqCst);
    let fd = SIGNAL_PIPE_WR.load(Ordering::Acquire);
    if fd >= 0 {
        let byte = [sig as u8];
        #[allow(unsafe_code)]
        // SAFETY: `libc::write` is async-signal-safe; `fd` is a non-blocking pipe owned by the
        // live `CliSignalGuard`, and `byte` is a valid 1-byte stack buffer.
        unsafe {
            let _ = libc::write(fd, byte.as_ptr().cast(), 1);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StopReason {
    Signaled(i32),
    HostGone,
}

struct SignalTarget {
    supervisor: Arc<Supervisor>,
    grant: Id,
    guest_pid: u32,
}

/// Creates a POSIX pipe `(read_end, write_end)` with `FD_CLOEXEC` set on both descriptors.
///
/// Used by host callers (`ProcessPort` and `native_stop`) to pass a direct death-watch pipe to
/// `sandbox-run` whose write end stays strictly inside the host process (never inherited by
/// `sandbox-run` or any intermediate watcher shell).
pub(crate) fn make_host_death_pipe() -> std::io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0 as libc::c_int; 2];
    #[allow(unsafe_code)]
    // SAFETY: `fds` is a valid 2-element `c_int` array for POSIX `pipe(2)`.
    let rc = unsafe { libc::pipe(fds.as_mut_ptr()) };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    #[allow(unsafe_code)]
    // SAFETY: `pipe(2)` succeeded and returned two freshly opened owned descriptors.
    let (rd, wr) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    for fd in [rd.as_raw_fd(), wr.as_raw_fd()] {
        #[allow(unsafe_code)]
        // SAFETY: `fd` is a valid open pipe descriptor owned above.
        unsafe {
            let _ = libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
    }
    Ok((rd, wr))
}

fn make_signal_pipe() -> std::io::Result<(OwnedFd, OwnedFd)> {
    let (rd, wr) = make_host_death_pipe()?;
    #[allow(unsafe_code)]
    // SAFETY: `wr` is a valid open pipe descriptor owned above.
    unsafe {
        let flags = libc::fcntl(wr.as_raw_fd(), libc::F_GETFL);
        if flags >= 0 {
            let _ = libc::fcntl(wr.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
    Ok((rd, wr))
}

/// Takes ownership of the inherited `--host-fd <N>` death-watch read descriptor and guarantees it
/// can NEVER leak into `sandbox-guest` or any guest command (`F_DUPFD_CLOEXEC` + closing `raw_fd`
/// if `>= 3`, or replacing fd 0 with `/dev/null` if `0`).
fn take_host_death_fd(raw_fd: libc::c_int) -> std::io::Result<OwnedFd> {
    if raw_fd != libc::STDIN_FILENO && raw_fd < 3 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("invalid --host-fd {raw_fd}"),
        ));
    }
    #[allow(unsafe_code)]
    // SAFETY: POSIX `F_DUPFD_CLOEXEC` validates `raw_fd` and atomically creates a CLOEXEC duplicate.
    let duped = unsafe { libc::fcntl(raw_fd, libc::F_DUPFD_CLOEXEC, 3) };
    if duped < 0 {
        return Err(std::io::Error::last_os_error());
    }
    #[allow(unsafe_code)]
    // SAFETY: `duped` is a newly created owned descriptor >= 3 with `FD_CLOEXEC`.
    let owned = unsafe { OwnedFd::from_raw_fd(duped) };
    if raw_fd >= 3 {
        #[allow(unsafe_code)]
        // SAFETY: `raw_fd` was handed exclusively to `sandbox-run` via `--host-fd`.
        unsafe {
            let _ = libc::close(raw_fd);
        }
    } else if raw_fd == libc::STDIN_FILENO {
        if let Ok(devnull) = std::fs::File::open("/dev/null") {
            #[allow(unsafe_code)]
            // SAFETY: atomically replaces fd 0 with `/dev/null`, releasing the original pipe ref.
            unsafe {
                let _ = libc::dup2(devnull.as_raw_fd(), libc::STDIN_FILENO);
            }
        } else {
            #[allow(unsafe_code)]
            // SAFETY: fallback marks fd 0 close-on-exec if `/dev/null` cannot be opened.
            unsafe {
                let _ = libc::fcntl(libc::STDIN_FILENO, libc::F_SETFD, libc::FD_CLOEXEC);
            }
        }
    }
    Ok(owned)
}

fn revoke_bound_target(target: &Arc<Mutex<Option<SignalTarget>>>) {
    let active = target
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(SignalTarget {
        supervisor,
        grant,
        guest_pid,
    }) = active
    {
        if guest_pid > 1 {
            #[allow(unsafe_code)]
            // SAFETY: `guest_pid` is our live unreaped supervised guest process (`> 1`).
            let rc = unsafe { libc::kill(guest_pid as libc::pid_t, libc::SIGUSR2) };
            if rc == 0 {
                let deadline = Instant::now() + Duration::from_millis(100);
                while Instant::now() < deadline && !is_pid_gone_or_zombie(guest_pid) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
        let _ = supervisor.revoke(&grant);
    }
}

fn watch_signals_and_host_poll(
    sig_rd: OwnedFd,
    host_fd: Option<OwnedFd>,
    target: Arc<Mutex<Option<SignalTarget>>>,
    host_gone: Arc<AtomicBool>,
) {
    let mut host_active = host_fd.is_some();
    let mut buf = [0u8; 64];
    loop {
        let mut pfds = [
            libc::pollfd {
                fd: sig_rd.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: if host_active {
                    host_fd.as_ref().map_or(-1, AsRawFd::as_raw_fd)
                } else {
                    -1
                },
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let nfds: libc::nfds_t = if host_active { 2 } else { 1 };
        #[allow(unsafe_code)]
        // SAFETY: `pfds` points to `nfds` valid `pollfd` entries owned by this thread.
        let rc = unsafe { libc::poll(pfds.as_mut_ptr(), nfds, -1) };
        if rc < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        if host_active && pfds[1].revents != 0 {
            let revents = pfds[1].revents;
            let hfd = pfds[1].fd;
            let eof = if (revents & libc::POLLIN) != 0 {
                #[allow(unsafe_code)]
                // SAFETY: `hfd` is owned by `host_fd` and `buf` is valid stack memory.
                let n = unsafe { libc::read(hfd, buf.as_mut_ptr().cast(), buf.len()) };
                n == 0
                    || (n < 0
                        && std::io::Error::last_os_error().kind()
                            != std::io::ErrorKind::Interrupted)
            } else {
                (revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)) != 0
            };
            if eof {
                host_gone.store(true, Ordering::SeqCst);
                revoke_bound_target(&target);
                host_active = false;
            }
        }
        if pfds[0].revents != 0 {
            let revents = pfds[0].revents;
            if (revents & libc::POLLIN) != 0 {
                #[allow(unsafe_code)]
                // SAFETY: `sig_rd` is an owned open pipe descriptor and `buf` is valid memory.
                let n = unsafe {
                    libc::read(sig_rd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len())
                };
                if n > 0 {
                    if CAUGHT_SIGNAL.load(Ordering::SeqCst) != 0 {
                        revoke_bound_target(&target);
                    }
                } else if n == 0 {
                    return;
                } else if std::io::Error::last_os_error().kind()
                    != std::io::ErrorKind::Interrupted
                {
                    return;
                }
            } else if (revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)) != 0 {
                return;
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn watch_signals_and_host_macos(
    sig_rd: OwnedFd,
    host_fd: Option<OwnedFd>,
    target: Arc<Mutex<Option<SignalTarget>>>,
    host_gone: Arc<AtomicBool>,
) {
    #[allow(unsafe_code)]
    // SAFETY: `kqueue(2)` takes no arguments.
    let kq_raw = unsafe { libc::kqueue() };
    if kq_raw < 0 {
        watch_signals_and_host_poll(sig_rd, host_fd, target, host_gone);
        return;
    }
    #[allow(unsafe_code)]
    // SAFETY: `kq_raw` is a freshly opened kqueue descriptor.
    let kq = unsafe {
        let _ = libc::fcntl(kq_raw, libc::F_SETFD, libc::FD_CLOEXEC);
        OwnedFd::from_raw_fd(kq_raw)
    };
    let mut changes = Vec::with_capacity(2);
    changes.push(libc::kevent {
        ident: sig_rd.as_raw_fd() as libc::uintptr_t,
        filter: libc::EVFILT_READ,
        flags: libc::EV_ADD | libc::EV_ENABLE,
        fflags: 0,
        data: 0,
        udata: std::ptr::null_mut(),
    });
    let mut host_active = host_fd.is_some();
    if let Some(ref hfd) = host_fd {
        changes.push(libc::kevent {
            ident: hfd.as_raw_fd() as libc::uintptr_t,
            filter: libc::EVFILT_READ,
            flags: libc::EV_ADD | libc::EV_ENABLE,
            fflags: 0,
            data: 0,
            udata: std::ptr::null_mut(),
        });
    }
    #[allow(unsafe_code)]
    // SAFETY: `changes` points to valid `kevent` structs for registering on `kq`.
    let rc = unsafe {
        libc::kevent(
            kq.as_raw_fd(),
            changes.as_ptr(),
            changes.len() as libc::c_int,
            std::ptr::null_mut(),
            0,
            std::ptr::null(),
        )
    };
    if rc < 0 {
        drop(kq);
        watch_signals_and_host_poll(sig_rd, host_fd, target, host_gone);
        return;
    }
    #[allow(unsafe_code)]
    // SAFETY: `kevent` is a plain C struct safe to zero-initialize.
    let mut events: [libc::kevent; 4] = unsafe { std::mem::zeroed() };
    let mut buf = [0u8; 64];
    loop {
        #[allow(unsafe_code)]
        // SAFETY: `events` is a valid writable array of 4 `kevent` entries.
        let n = unsafe {
            libc::kevent(
                kq.as_raw_fd(),
                std::ptr::null(),
                0,
                events.as_mut_ptr(),
                events.len() as libc::c_int,
                std::ptr::null(),
            )
        };
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        for ev in &events[..n as usize] {
            let ident = ev.ident as libc::c_int;
            let flags = ev.flags;
            if ident == sig_rd.as_raw_fd() {
                #[allow(unsafe_code)]
                // SAFETY: `sig_rd` is an owned open descriptor and `buf` is valid memory.
                let r = unsafe {
                    libc::read(sig_rd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len())
                };
                if r > 0 {
                    if CAUGHT_SIGNAL.load(Ordering::SeqCst) != 0 {
                        revoke_bound_target(&target);
                    }
                } else if r == 0 || (flags & libc::EV_EOF) != 0 {
                    return;
                }
            } else if host_active && host_fd.as_ref().is_some_and(|h| h.as_raw_fd() == ident) {
                #[allow(unsafe_code)]
                // SAFETY: `ident` is the open fd owned by `host_fd` and `buf` is valid memory.
                let r = unsafe { libc::read(ident, buf.as_mut_ptr().cast(), buf.len()) };
                let eof = r == 0
                    || (r < 0
                        && std::io::Error::last_os_error().kind()
                            != std::io::ErrorKind::Interrupted)
                    || ((flags & libc::EV_EOF) != 0 && r <= 0);
                if eof {
                    host_gone.store(true, Ordering::SeqCst);
                    revoke_bound_target(&target);
                    let del = libc::kevent {
                        ident: ident as libc::uintptr_t,
                        filter: libc::EVFILT_READ,
                        flags: libc::EV_DELETE,
                        fflags: 0,
                        data: 0,
                        udata: std::ptr::null_mut(),
                    };
                    #[allow(unsafe_code)]
                    // SAFETY: `del` is a valid stack `kevent` removing `ident` from `kq`.
                    unsafe {
                        let _ = libc::kevent(
                            kq.as_raw_fd(),
                            &raw const del,
                            1,
                            std::ptr::null_mut(),
                            0,
                            std::ptr::null(),
                        );
                    }
                    host_active = false;
                }
            }
        }
    }
}

/// Async-signal-safe `SIGTERM`/`SIGINT`/`SIGHUP` and direct `--host-fd` death-watch guard for CLI
/// `sandbox-run` invocations.
///
/// Installed only by [`main`] (never by library callers of [`fenced_shell_carrying`]). On signal
/// delivery or EOF on the direct host death-watch pipe (`--host-fd`), a lightweight watcher thread
/// (using `kqueue` `EVFILT_READ` on macOS and `poll` on Linux) signals `sandbox-guest` for instant
/// descendant sweep and calls `supervisor.revoke(&grant)` so the child process group (`PGID_2`)
/// and every tracked descendant PGID/PID are killed and reaped while `lease.step(...)` is in
/// flight; when `CliSignalGuard` drops after `ChildLease`, joining the watcher guarantees
/// `Running` (and any macOS `SealedCopy` temp dir) is already dropped before `sandbox-run` exits.
struct CliSignalGuard {
    target: Arc<Mutex<Option<SignalTarget>>>,
    host_gone: Arc<AtomicBool>,
    pipe_wr: Option<OwnedFd>,
    watcher: Option<std::thread::JoinHandle<()>>,
    previous: Vec<(libc::c_int, libc::sigaction)>,
}

impl CliSignalGuard {
    fn install(host_fd: Option<OwnedFd>) -> Self {
        let target = Arc::new(Mutex::new(None::<SignalTarget>));
        let host_gone = Arc::new(AtomicBool::new(false));
        CAUGHT_SIGNAL.store(0, Ordering::SeqCst);
        let Ok((rd, wr)) = make_signal_pipe() else {
            return Self {
                target,
                host_gone,
                pipe_wr: None,
                watcher: None,
                previous: Vec::new(),
            };
        };
        let watcher_target = Arc::clone(&target);
        let watcher_host_gone = Arc::clone(&host_gone);
        let Ok(watcher) = std::thread::Builder::new()
            .name("sandbox-run signal watcher".into())
            .spawn(move || {
                #[cfg(target_os = "macos")]
                watch_signals_and_host_macos(rd, host_fd, watcher_target, watcher_host_gone);
                #[cfg(not(target_os = "macos"))]
                watch_signals_and_host_poll(rd, host_fd, watcher_target, watcher_host_gone);
            })
        else {
            return Self {
                target,
                host_gone,
                pipe_wr: None,
                watcher: None,
                previous: Vec::new(),
            };
        };
        SIGNAL_PIPE_WR.store(wr.as_raw_fd(), Ordering::SeqCst);
        let mut previous = Vec::with_capacity(HANDLED_SIGNALS.len());
        for sig in HANDLED_SIGNALS {
            #[allow(unsafe_code)]
            // SAFETY: `sa` and `old` are valid stack-allocated `sigaction` structs and
            // `handle_termination_signal` uses only async-signal-safe operations.
            unsafe {
                let mut sa: libc::sigaction = std::mem::zeroed();
                sa.sa_sigaction = handle_termination_signal as *const () as libc::sighandler_t;
                sa.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut sa.sa_mask);
                let mut old: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(sig, &sa, &mut old) == 0 {
                    previous.push((sig, old));
                }
            }
        }
        Self {
            target,
            host_gone,
            pipe_wr: Some(wr),
            watcher: Some(watcher),
            previous,
        }
    }

    fn bind(&self, supervisor: Arc<Supervisor>, grant: Id, guest_pid: u32) -> Option<StopReason> {
        let mut slot = self.target.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(reason) = self.stopped() {
            return Some(reason);
        }
        *slot = Some(SignalTarget {
            supervisor,
            grant,
            guest_pid,
        });
        None
    }

    fn stopped(&self) -> Option<StopReason> {
        let sig = CAUGHT_SIGNAL.load(Ordering::SeqCst);
        if sig != 0 {
            return Some(StopReason::Signaled(sig));
        }
        if self.host_gone.load(Ordering::SeqCst) {
            return Some(StopReason::HostGone);
        }
        None
    }
}

impl Drop for CliSignalGuard {
    fn drop(&mut self) {
        *self.target.lock().unwrap_or_else(PoisonError::into_inner) = None;
        for &(sig, ref old) in &self.previous {
            #[allow(unsafe_code)]
            // SAFETY: `old` is the valid `sigaction` previously saved by `libc::sigaction`.
            unsafe {
                let _ = libc::sigaction(sig, old, std::ptr::null_mut());
            }
        }
        SIGNAL_PIPE_WR.store(-1, Ordering::SeqCst);
        drop(self.pipe_wr.take());
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}

fn signal_exit_code(sig: i32) -> ExitCode {
    ExitCode::from(u8::try_from(128 + sig).unwrap_or(143))
}

fn stop_exit_code(reason: StopReason) -> ExitCode {
    match reason {
        StopReason::Signaled(sig) => signal_exit_code(sig),
        StopReason::HostGone => signal_exit_code(libc::SIGTERM),
    }
}

enum ShellRunError {
    Refused(Refusal),
    Stopped(StopReason),
}

/// [`fenced_shell`] for a seat's run with its carriage (row seat-sandbox-green-behind-fence): the fence also carries
/// the git folder its worktree commits into, the seats' side of the door with this program, and the seat's key folder.
pub fn fenced_shell_carrying(run: &Path, line: &str, pairs: &[&str], keep: usize, admit: &Admitted, carry: &Carriage) -> Result<ShellReceipt, Refusal> {
    match fenced_shell_carrying_inner(run, line, pairs, keep, admit, carry, None) {
        Ok(receipt) => Ok(receipt),
        Err(ShellRunError::Refused(refusal)) => Err(refusal),
        Err(ShellRunError::Stopped(_)) => unreachable!("no signal guard was installed"),
    }
}

fn fenced_shell_carrying_inner(
    run: &Path,
    line: &str,
    pairs: &[&str],
    keep: usize,
    admit: &Admitted,
    carry: &Carriage,
    signals: Option<&CliSignalGuard>,
) -> Result<ShellReceipt, ShellRunError> {
    if let Some(reason) = signals.and_then(CliSignalGuard::stopped) {
        return Err(ShellRunError::Stopped(reason));
    }
    let runner = match std::env::current_exe().and_then(|exe| Ok((std::fs::read(&exe)?, exe))) {
        Ok((bytes, program)) => PinnedBuild { hash: ContentHash::of(&bytes), program, args: vec!["sandbox-guest".into(), run.display().to_string(), "--sh".into()] },
        Err(e) => {
            return Err(ShellRunError::Refused(Refusal::new(
                crate::child::FENCE_NOT_PROVED,
                format!("this program's own build was not read: {e}"),
            )));
        }
    };
    let mut folders = Vec::new();
    for folder in admit.reads.iter().chain(&admit.writes).chain(&admit.tmp) {
        match std::fs::canonicalize(folder) {
            Ok(real) => folders.push(real),
            Err(e) => {
                return Err(ShellRunError::Refused(Refusal::new(
                    crate::child::FENCE_NOT_PROVED,
                    format!(
                        "the admitted folder {} is no folder of this machine: {e}",
                        folder.display()
                    ),
                )));
            }
        }
    }
    let mut writes = folders.split_off(admit.reads.len());
    let mut tmp = admit.tmp.as_ref().and_then(|_| writes.pop());
    let mut reads: Vec<PathBuf> = readable().into_iter().chain(folders).collect();
    // a seat's carriage (row seat-sandbox-green-behind-fence), beside what the Owner admitted
    let (mut files, mut named) = (Vec::new(), Vec::new());
    if let Some((common, written, name)) = carry.git.then(|| git_folder(run)).flatten() {
        reads.push(common);
        writes.extend(written);
        named.push(name);
    }
    let doors: Vec<&PathBuf> = carry.doors.iter().filter(|d| d.exists()).collect();
    if !doors.is_empty() {
        files.push(runner.program.clone());
    }
    for door in doors {
        files.push(door.clone());
        named.push(format!("door:{}", door.display()));
    }
    for key in carry.keys.iter().filter(|k| k.is_dir()) {
        reads.push(key.clone());
        named.push(format!("key:{}", key.display()));
    }
    // the toolchain the run is given (row fence-runs-toolchain-and-seat-scratch): each part read and run, a folder
    // beneath it, a file alone; and the seat's own scratch, written and its /tmp (the Owner's admitted one goes first)
    for tool in carry.tools.iter().filter_map(|t| std::fs::canonicalize(t).ok()) {
        if tool.is_dir() {
            reads.push(tool.clone());
        } else if tool.is_file() {
            files.push(tool.clone());
        } else {
            continue;
        }
        named.push(format!("tool:{}", tool.display()));
    }
    if let (None, Some(scratch)) = (&tmp, carry.scratch.as_ref().and_then(|s| std::fs::canonicalize(s).ok()).filter(|s| s.is_dir())) {
        named.push(format!("tmp:{}", scratch.display()));
        tmp = Some(scratch);
    }
    #[cfg(target_os = "macos")]
    let (fence, fence_name, budget) = if !carry.is_empty() {
        (
            Some(Fence::seatbelt_run_carrying_or_unproven(
                &runner,
                reads,
                run.to_path_buf(),
                writes,
                files,
                tmp,
            )),
            SEATBELT_RUN_FENCE,
            admitted_budget(),
        )
    } else if admit.is_empty() {
        (
            Some(Fence::seatbelt_run_or_unproven(
                &runner,
                readable(),
                run.to_path_buf(),
            )),
            SEATBELT_RUN_FENCE,
            shell_budget(),
        )
    } else {
        (
            Some(Fence::seatbelt_run_admitting_or_unproven(
                &runner,
                reads,
                run.to_path_buf(),
                writes,
                admit.sockets,
                tmp,
            )),
            SEATBELT_RUN_FENCE,
            admitted_budget(),
        )
    };
    #[cfg(not(target_os = "macos"))]
    let (fence, fence_name, budget) = if !carry.is_empty() {
        (
            Fence::landlock_run_carrying(&runner, reads, run.to_path_buf(), writes, files, tmp),
            LANDLOCK_RUN_FENCE,
            admitted_budget(),
        )
    } else if admit.is_empty() {
        (
            Fence::landlock_run(&runner, readable(), run.to_path_buf()),
            LANDLOCK_RUN_FENCE,
            shell_budget(),
        )
    } else {
        (
            Fence::landlock_run_admitting(
                &runner,
                reads,
                run.to_path_buf(),
                writes,
                admit.sockets,
                tmp,
            ),
            LANDLOCK_RUN_FENCE,
            admitted_budget(),
        )
    };
    let supervisor = Arc::new(Supervisor::new(vec![runner.clone()], fence.into_iter().collect()));
    let grant = Id::of(
        Purpose::new("host.sandbox_run"),
        &[run.as_os_str().as_encoded_bytes()],
    );
    if let Some(reason) = signals.and_then(CliSignalGuard::stopped) {
        return Err(ShellRunError::Stopped(reason));
    }
    let spec = ChildSpec {
        policy: ChildPolicy::Guest,
        build: runner.hash,
        fence: fence_name.clone(),
        grant,
        budget,
    };
    let mut lease = match supervisor.start(&spec) {
        Ok(lease) => lease,
        Err(refusal) => {
            if let Some(reason) = signals.and_then(CliSignalGuard::stopped) {
                return Err(ShellRunError::Stopped(reason));
            }
            return Err(ShellRunError::Refused(refusal));
        }
    };
    let guest_pid = lease.guest_id().unwrap_or_else(|| lease.process_id());
    if let Some(reason) = signals.and_then(|s| s.bind(Arc::clone(&supervisor), grant, guest_pid)) {
        let _ = supervisor.revoke(&grant);
        drop(lease);
        return Err(ShellRunError::Stopped(reason));
    }
    let fence_record = lease.fence_record().clone();
    let keep = keep.to_string();
    let message = [keep.as_str(), line]
        .into_iter()
        .chain(pairs.iter().copied())
        .collect::<Vec<_>>()
        .join("\0");
    let answer = match lease.step(message.as_bytes()) {
        Ok(answer) => answer,
        Err(refusal) => {
            drop(lease);
            if let Some(reason) = signals.and_then(CliSignalGuard::stopped) {
                return Err(ShellRunError::Stopped(reason));
            }
            return Err(ShellRunError::Refused(refusal));
        }
    };
    if let Some(reason) = signals.and_then(CliSignalGuard::stopped) {
        drop(lease);
        return Err(ShellRunError::Stopped(reason));
    }
    let _ = lease.reap();
    if let Some(reason) = signals.and_then(CliSignalGuard::stopped) {
        return Err(ShellRunError::Stopped(reason));
    }
    let receipt: serde_json::Value = serde_json::from_slice(&answer)
        .unwrap_or_else(|_| json!({"exit": null, "last": String::from_utf8_lossy(&answer)}));
    let lines = |key: &str| {
        receipt[key]
            .as_array()
            .map(|all| all.iter().filter_map(|l| l.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    };
    Ok(ShellReceipt {
        fence: fence_name,
        exit: receipt["exit"].as_i64().and_then(|c| i32::try_from(c).ok()),
        signal: receipt["exit"].as_str().map(str::to_string),
        last: receipt["last"].as_str().unwrap_or_default().to_string(),
        out: lines("out"),
        err: lines("err"),
        admitted: admit.text(),
        carried: named.join(" "),
        fence_record,
    })
}

fn shell_main(shell: &Shell, signals: &CliSignalGuard) -> ExitCode {
    let Ok(run) = std::fs::canonicalize(shell.run) else {
        eprintln!("the run's folder {} is no folder of this machine", shell.run);
        return ExitCode::from(2);
    };
    match fenced_shell_carrying_inner(
        &run,
        shell.line,
        shell.pairs,
        shell.keep,
        &shell.admit,
        &shell.carry,
        Some(signals),
    ) {
        Err(ShellRunError::Stopped(reason)) => stop_exit_code(reason),
        Err(ShellRunError::Refused(refusal)) if shell.plain => {
            println!("{}: {}", refusal.word, refusal.why);
            ExitCode::from(3)
        }
        Err(ShellRunError::Refused(refusal)) => refused(&refusal),
        Ok(receipt) if shell.plain => {
            let mut out = std::io::stdout().lock();
            for line in &receipt.out {
                let _ = writeln!(out, "{line}");
            }
            let _ = out.flush();
            for line in &receipt.err {
                eprintln!("{line}");
            }
            match (receipt.exit, &receipt.signal) {
                (Some(code), _) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
                (None, Some(_)) => ExitCode::from(137),
                (None, None) => ExitCode::from(1),
            }
        }
        Ok(receipt) => {
            let exit = receipt.exit.map_or_else(
                || {
                    receipt
                        .signal
                        .clone()
                        .map_or(serde_json::Value::Null, serde_json::Value::from)
                },
                serde_json::Value::from,
            );
            let mut out = json!({
                "fence": receipt.fence.as_str(),
                "fence_proved": receipt.fence_record.is_proved(),
                "admitted": receipt.admitted,
                "carried": receipt.carried,
                "command": shell.line,
                "exit": exit,
                "last": receipt.last,
                "out": receipt.out,
                "err": receipt.err,
            });
            if let Some(badge) = receipt.fence_record.badge() {
                out["fence_badge"] = json!(badge.as_str());
            }
            if let Some(reason) = receipt.fence_record.reason() {
                out["fence_reason"] = json!(reason);
            }
            println!("{out}");
            ExitCode::SUCCESS
        }
    }
}

/// `sandbox-run`: runs one program of the run's folder behind the fence and prints its receipt.
pub fn main(rest: &[&str]) -> ExitCode {
    let mut initial_host_fd: Option<libc::c_int> = None;
    let mut rest = rest;
    if let ["--host-fd", fd, more @ ..] = rest {
        let Some(parsed) = parse_host_fd_arg(fd) else {
            eprintln!("invalid --host-fd value: {fd}");
            return ExitCode::from(2);
        };
        initial_host_fd = Some(parsed);
        rest = more;
    }
    if let ["--sh", rest @ ..] = rest {
        let Some(shell) = shell_args(rest, initial_host_fd) else {
            eprintln!(
                "usage: sandbox-run --sh [--plain] [--keep <n>] [--admit <set>] \
                 [--carry <words>] [--host-fd <fd>] <run folder> <command line> [<NAME=value>...]"
            );
            return ExitCode::from(2);
        };
        let host_fd = match shell.host_fd.map(take_host_death_fd).transpose() {
            Ok(fd) => fd,
            Err(why) => {
                eprintln!("could not open --host-fd: {why}");
                return ExitCode::from(2);
            }
        };
        let signals = CliSignalGuard::install(host_fd);
        return shell_main(&shell, &signals);
    }
    let mut process = false;
    let mut host_fd_num = initial_host_fd;
    loop {
        match rest {
            ["--fence", "process", more @ ..] if !process => {
                process = true;
                rest = more;
            }
            ["--host-fd", fd, more @ ..] if host_fd_num.is_none() => {
                let Some(parsed) = parse_host_fd_arg(fd) else {
                    eprintln!("invalid --host-fd value: {fd}");
                    return ExitCode::from(2);
                };
                host_fd_num = Some(parsed);
                rest = more;
            }
            _ => break,
        }
    }
    let [run, command, args @ ..] = rest else {
        eprintln!(
            "usage: sandbox-run [--fence process] [--host-fd <fd>] \
             <run folder> <program in it> [<args>...]"
        );
        return ExitCode::from(2);
    };
    let host_fd = match host_fd_num.map(take_host_death_fd).transpose() {
        Ok(fd) => fd,
        Err(why) => {
            eprintln!("could not open --host-fd: {why}");
            return ExitCode::from(2);
        }
    };
    let signals = CliSignalGuard::install(host_fd);
    program_main(process, run, command, args, &signals)
}

fn program_main(
    process: bool,
    run: &str,
    command: &str,
    args: &[&str],
    signals: &CliSignalGuard,
) -> ExitCode {
    if let Some(reason) = signals.stopped() {
        return stop_exit_code(reason);
    }
    let Ok(run) = std::fs::canonicalize(run) else {
        eprintln!("the run's folder {run} is no folder of this machine");
        return ExitCode::from(2);
    };
    if !plain(command) {
        return refused(&Refusal::new(COMMAND_NOT_IN_RUN, format!("{command} is not a file of the run's folder, named plainly")));
    }
    let runner = match std::env::current_exe().and_then(|exe| Ok((std::fs::read(&exe)?, exe))) {
        Ok((bytes, program)) => PinnedBuild { hash: ContentHash::of(&bytes), program, args: vec!["sandbox-guest".into(), run.display().to_string()] },
        Err(e) => {
            eprintln!("this program's own build was not read: {e}");
            return ExitCode::from(1);
        }
    };
    // The fence is admitted only where it is proved here, with the run's folder in place; else nothing runs.
    let (fence, name) = if process {
        (Some(Fence::process()), PROCESS_FENCE)
    } else {
        #[cfg(target_os = "macos")]
        {
            (
                Some(Fence::seatbelt_run_or_unproven(
                    &runner,
                    readable(),
                    run.clone(),
                )),
                SEATBELT_RUN_FENCE,
            )
        }
        #[cfg(not(target_os = "macos"))]
        {
            (
                Fence::landlock_run(&runner, readable(), run.clone()),
                LANDLOCK_RUN_FENCE,
            )
        }
    };
    let supervisor = Arc::new(Supervisor::new(vec![runner.clone()], fence.into_iter().collect()));
    let grant = Id::of(
        Purpose::new("host.sandbox_run"),
        &[run.as_os_str().as_encoded_bytes()],
    );
    if let Some(reason) = signals.stopped() {
        return stop_exit_code(reason);
    }
    let spec = ChildSpec {
        policy: ChildPolicy::Guest,
        build: runner.hash,
        fence: name.clone(),
        grant,
        budget: budget(),
    };
    let mut lease = match supervisor.start(&spec) {
        Ok(lease) => lease,
        Err(refusal) => {
            if let Some(reason) = signals.stopped() {
                return stop_exit_code(reason);
            }
            return refused(&refusal);
        }
    };
    let guest_pid = lease.guest_id().unwrap_or_else(|| lease.process_id());
    if let Some(reason) = signals.bind(Arc::clone(&supervisor), grant, guest_pid) {
        let _ = supervisor.revoke(&grant);
        drop(lease);
        return stop_exit_code(reason);
    }
    let fence_record = lease.fence_record().clone();
    let message = std::iter::once(command)
        .chain(args.iter().copied())
        .collect::<Vec<_>>()
        .join("\0");
    let answer = match lease.step(message.as_bytes()) {
        Ok(answer) => answer,
        Err(refusal) => {
            drop(lease);
            if let Some(reason) = signals.stopped() {
                return stop_exit_code(reason);
            }
            return refused(&refusal);
        }
    };
    if let Some(reason) = signals.stopped() {
        drop(lease);
        return stop_exit_code(reason);
    }
    let _ = lease.reap();
    if let Some(reason) = signals.stopped() {
        return stop_exit_code(reason);
    }
    let receipt: serde_json::Value = serde_json::from_slice(&answer)
        .unwrap_or_else(|_| json!({"exit": null, "last": String::from_utf8_lossy(&answer)}));
    let mut out = json!({
        "fence": name.as_str(),
        "fence_proved": fence_record.is_proved(),
        "command": command,
        "exit": receipt["exit"],
        "last": receipt["last"],
    });
    if let Some(badge) = fence_record.badge() {
        out["fence_badge"] = json!(badge.as_str());
    }
    if let Some(reason) = fence_record.reason() {
        out["fence_reason"] = json!(reason);
    }
    println!("{out}");
    ExitCode::SUCCESS
}

/// A file name with no folder in it.
fn plain(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\0')
}

const GUEST_RUNNING: u8 = 0;
const GUEST_DONE: u8 = 1;
const GUEST_PARENT_GONE: u8 = 2;
const GUEST_IMMEDIATE_KILL: u8 = 3;

static GUEST_USR2_PIPE_WR: AtomicI32 = AtomicI32::new(-1);

extern "C" fn handle_guest_immediate_kill(_sig: libc::c_int) {
    let fd = GUEST_USR2_PIPE_WR.load(Ordering::Acquire);
    if fd >= 0 {
        let byte = [1u8];
        #[allow(unsafe_code)]
        // SAFETY: `libc::write` is async-signal-safe; `fd` is an open non-blocking pipe owned by
        // `GuestWatch` for the lifetime of `sandbox-guest`.
        unsafe {
            let _ = libc::write(fd, byte.as_ptr().cast(), 1);
        }
    }
}

/// Checks whether `pid` has exited (or become a zombie) without reaping it.
fn child_exited_unreaped(pid: u32) -> bool {
    if pid <= 1 {
        return true;
    }
    #[allow(unsafe_code)]
    // SAFETY: `siginfo_t` is a plain C struct; `waitid(WNOWAIT | WNOHANG)` probes without reaping.
    let (ret, si_pid) = unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let ret = libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &raw mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        );
        #[cfg(target_os = "macos")]
        let si_pid = info.si_pid;
        #[cfg(not(target_os = "macos"))]
        let si_pid = info.si_pid();
        (ret, si_pid)
    };
    if ret == 0 {
        return si_pid != 0;
    }
    is_pid_gone_or_zombie(pid)
}

/// Shared state between `sandbox-guest` and its parent-death / descendant-tracking watchdog.
///
/// The single atomic `state` enforces mutually exclusive `RUNNING -> DONE` vs
/// `RUNNING -> PARENT_GONE` / `RUNNING -> IMMEDIATE_KILL` transitions so clean completion can
/// never mask parent-death teardown, while `descendants` tracks every descendant PID and external
/// descendant PGID (`setsid`, `set -m`) for teardown at every exit path.
struct GuestWatch {
    child_pid: AtomicU32,
    state: AtomicU8,
    descendants: Mutex<DescendantState>,
    _usr2_wr: Option<OwnedFd>,
    #[cfg(target_os = "macos")]
    my_euid: libc::uid_t,
    #[cfg(target_os = "macos")]
    same_sandbox_isolated: bool,
    #[cfg(target_os = "macos")]
    run_token: Option<String>,
    #[cfg(target_os = "macos")]
    run_token_env: Option<String>,
}

impl GuestWatch {
    fn new(shell: bool) -> (Self, Option<OwnedFd>) {
        #[allow(unsafe_code)]
        // SAFETY: POSIX `getpid` takes no pointers.
        let self_pid = unsafe { libc::getpid() };

        #[cfg(target_os = "macos")]
        let run_start = query_proc_macos(self_pid)
            .map(|info| info.start)
            .unwrap_or(ProcStartTime::ZERO);
        #[cfg(not(target_os = "macos"))]
        let run_start = query_proc_linux(self_pid)
            .map(|info| info.start)
            .unwrap_or(ProcStartTime::ZERO);

        #[cfg(target_os = "macos")]
        let (my_euid, same_sandbox_isolated, run_token, run_token_env) = {
            #[allow(unsafe_code)]
            // SAFETY: POSIX `geteuid` takes no pointers.
            let my_euid = unsafe { libc::geteuid() };
            let isolated = macos_probe_same_sandbox_isolated(self_pid);
            let token = if shell && !isolated {
                let mut rand = [0u8; 16];
                if getrandom::getrandom(&mut rand).is_ok() {
                    let mut hex = String::with_capacity(32);
                    for byte in rand {
                        use std::fmt::Write as _;
                        let _ = write!(&mut hex, "{byte:02x}");
                    }
                    Some(hex)
                } else {
                    None
                }
            } else {
                None
            };
            let env_entry = token
                .as_ref()
                .map(|t| format!("ONEIRON_SANDBOX_RUN_TOKEN={t}"));
            (my_euid, isolated, token, env_entry)
        };
        #[cfg(not(target_os = "macos"))]
        let _ = shell;

        let (usr2_rd, usr2_wr) = match make_signal_pipe() {
            Ok((rd, wr)) => {
                GUEST_USR2_PIPE_WR.store(wr.as_raw_fd(), Ordering::SeqCst);
                #[allow(unsafe_code)]
                // SAFETY: `sa` is a valid stack `sigaction` struct; `handle_guest_immediate_kill`
                // uses only async-signal-safe `write(2)`.
                unsafe {
                    let mut sa: libc::sigaction = std::mem::zeroed();
                    sa.sa_sigaction =
                        handle_guest_immediate_kill as *const () as libc::sighandler_t;
                    sa.sa_flags = libc::SA_RESTART;
                    libc::sigemptyset(&mut sa.sa_mask);
                    let _ = libc::sigaction(libc::SIGUSR2, &sa, std::ptr::null_mut());
                }
                (Some(rd), Some(wr))
            }
            Err(_) => (None, None),
        };

        let boundary = KillBoundary::current_with_start(run_start);
        (
            Self {
                child_pid: AtomicU32::new(0),
                state: AtomicU8::new(GUEST_RUNNING),
                descendants: Mutex::new(DescendantState::new(boundary)),
                _usr2_wr: usr2_wr,
                #[cfg(target_os = "macos")]
                my_euid,
                #[cfg(target_os = "macos")]
                same_sandbox_isolated,
                #[cfg(target_os = "macos")]
                run_token,
                #[cfg(target_os = "macos")]
                run_token_env,
            },
            usr2_rd,
        )
    }

    #[cfg(target_os = "macos")]
    fn run_token(&self) -> Option<&str> {
        self.run_token.as_deref()
    }

    fn mark_parent_gone(&self) -> bool {
        self.state
            .compare_exchange(
                GUEST_RUNNING,
                GUEST_PARENT_GONE,
                Ordering::SeqCst,
                Ordering::SeqCst,
            )
            .is_ok()
    }

    fn mark_immediate_kill(&self) -> bool {
        self.state
            .compare_exchange(
                GUEST_RUNNING,
                GUEST_IMMEDIATE_KILL,
                Ordering::SeqCst,
                Ordering::SeqCst,
            )
            .is_ok()
    }

    fn finish_cleanly(&self) -> bool {
        self.state
            .compare_exchange(
                GUEST_RUNNING,
                GUEST_DONE,
                Ordering::SeqCst,
                Ordering::SeqCst,
            )
            .is_ok()
    }

    fn stopping(&self) -> bool {
        matches!(
            self.state.load(Ordering::SeqCst),
            GUEST_PARENT_GONE | GUEST_IMMEDIATE_KILL
        )
    }

    fn root_pids(&self) -> [i32; 2] {
        let self_pid = self
            .descendants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .boundary()
            .self_pid;
        let child = self.child_pid.load(Ordering::SeqCst) as i32;
        [self_pid, child]
    }

    #[cfg(target_os = "macos")]
    fn scan_descendants(&self) -> Vec<i32> {
        let roots = self.root_pids();
        let mut state = self
            .descendants
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut newly = macos_walk_descendants(&roots, &mut state);
        if self.same_sandbox_isolated {
            let extra = macos_scan_same_sandbox(&mut state, self.my_euid);
            if !extra.is_empty() {
                let more = macos_walk_descendants(&extra, &mut state);
                newly.extend(extra);
                newly.extend(more);
            }
        } else if let Some(ref env_entry) = self.run_token_env {
            let extra = macos_scan_run_token(&mut state, self.my_euid, env_entry.as_bytes());
            if !extra.is_empty() {
                let more = macos_walk_descendants(&extra, &mut state);
                newly.extend(extra);
                newly.extend(more);
            }
        }
        newly
    }

    #[cfg(not(target_os = "macos"))]
    fn scan_descendants(&self) {
        let roots = self.root_pids();
        let mut state = self
            .descendants
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let _ = linux_walk_descendants(&roots, &mut state);
    }

    fn scan_and_plan_targets(&self) -> Vec<SafeKillTarget> {
        let roots = self.root_pids();
        let mut state = self
            .descendants
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        #[cfg(target_os = "macos")]
        {
            let _ = macos_walk_descendants(&roots, &mut state);
            if self.same_sandbox_isolated {
                let extra = macos_scan_same_sandbox(&mut state, self.my_euid);
                if !extra.is_empty() {
                    let _ = macos_walk_descendants(&extra, &mut state);
                }
            } else if let Some(ref env_entry) = self.run_token_env {
                let extra = macos_scan_run_token(&mut state, self.my_euid, env_entry.as_bytes());
                if !extra.is_empty() {
                    let _ = macos_walk_descendants(&extra, &mut state);
                }
            }
            state.plan_targets(query_proc_macos, macos_query_pgrp_members)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let snapshot = linux_walk_descendants(&roots, &mut state);
            state.plan_targets(query_proc_linux, |pgid| {
                snapshot.as_deref().map(|all| {
                    all.iter()
                        .copied()
                        .filter(|proc_info| proc_info.pgid == pgid)
                        .collect()
                })
            })
        }
    }

    /// Kills every surviving descendant process and external descendant process group (`setsid`,
    /// `set -m`, background children) at normal command completion BEFORE `sandbox-guest` returns
    /// its receipt (without killing `sandbox-guest` itself).
    fn kill_surviving_descendants(&self) {
        let deadline = Instant::now() + Duration::from_millis(300);
        loop {
            #[cfg(not(target_os = "macos"))]
            linux_reap_any_children();
            let targets = self.scan_and_plan_targets();
            if targets.is_empty() {
                return;
            }
            for target in targets {
                send_safe_target(target, libc::SIGKILL);
            }
            if Instant::now() >= deadline {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Ensures `sandbox-guest` leads its own process group when started directly outside a supervisor
/// (so `-getpgrp()` signaling never hits the caller's process group). Under `Supervisor::start`,
/// macOS sets `process_group(0)` (`getpgrp() == pid`) and Linux Landlock runs `sandbox-guest` as
/// PID 1 in a private PID namespace (`pid == 1`), so this never calls `setpgid` behind Linux's
/// minimal seccomp filter. On Linux outside a PID namespace (`pid > 1`), also marks this process
/// as a child subreaper so reparented `setsid` daemons are adopted directly by `sandbox-guest`.
fn ensure_own_process_group() {
    #[allow(unsafe_code)]
    // SAFETY: `getpid`, `getpgrp`, `setpgid(0, 0)`, and `prctl(PR_SET_CHILD_SUBREAPER)` take no
    // pointers and are standard OS calls.
    unsafe {
        let pid = libc::getpid();
        if pid > 1 {
            if libc::getpgrp() != pid {
                let _ = libc::setpgid(0, 0);
            }
            #[cfg(target_os = "linux")]
            {
                let _ = libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0);
            }
        }
    }
}

fn guest_group_target() -> Option<libc::pid_t> {
    #[allow(unsafe_code)]
    // SAFETY: `getpid` and `getpgrp` have no preconditions or side effects.
    let (my_pid, pgid) = unsafe { (libc::getpid(), libc::getpgrp()) };
    if pgid > 1 && pgid == my_pid {
        Some(-pgid)
    } else if my_pid == 1 {
        Some(if pgid > 1 { -pgid } else { 0 })
    } else {
        None
    }
}

/// Tears down EVERY tracked external descendant PGID and descendant PID first, then signals our
/// own guest process group (`PGID_2`) with `SIGKILL` and exits immediately. Never returns.
fn kill_guest_group_and_exit(watch: &GuestWatch) -> ! {
    let deadline = Instant::now() + Duration::from_millis(150);
    loop {
        let targets = watch.scan_and_plan_targets();
        if targets.is_empty() {
            break;
        }
        for target in targets {
            send_safe_target(target, libc::SIGKILL);
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let pid = watch.child_pid.load(Ordering::SeqCst);
    if pid > 1 {
        #[allow(unsafe_code)]
        // SAFETY: `pid` is our live unreaped child while `> 1`.
        unsafe {
            let _ = libc::kill(pid as libc::pid_t, libc::SIGKILL);
        }
    }
    if let Some(target) = guest_group_target() {
        #[allow(unsafe_code)]
        // SAFETY: atomically kills our own process group (`PGID_2`) and all remaining members
        // (or all group members in our private PID namespace when `my_pid == 1`).
        unsafe {
            let _ = libc::kill(target, libc::SIGKILL);
        }
    }
    #[allow(unsafe_code)]
    // SAFETY: immediate fallback exit if self-`SIGKILL` did not terminate this process
    // (e.g., PID 1 in a private Linux PID namespace, where exiting destroys the namespace).
    unsafe {
        libc::_exit(137);
    }
}

fn graceful_teardown_on_parent_gone(watch: &GuestWatch) -> ! {
    #[allow(unsafe_code)]
    // SAFETY: ignoring `SIGTERM` via `sigaction` prevents `-getpgrp()` signaling from killing
    // this watchdog before `SIGKILL` escalation.
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = libc::SIG_IGN;
        libc::sigemptyset(&mut sa.sa_mask);
        let _ = libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut());
    }
    for target in watch.scan_and_plan_targets() {
        send_safe_target(target, libc::SIGTERM);
    }
    if let Some(target) = guest_group_target() {
        #[allow(unsafe_code)]
        // SAFETY: `target` is our own process group (`-pgid`) or `0` inside a private PID
        // namespace where this process is PID 1.
        unsafe {
            let _ = libc::kill(target, libc::SIGTERM);
        }
    }
    let pid = watch.child_pid.load(Ordering::SeqCst);
    if pid > 1 {
        #[allow(unsafe_code)]
        // SAFETY: `pid` is our live unreaped child while `> 1`.
        unsafe {
            let _ = libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
    }
    const GRACE: Duration = Duration::from_millis(400);
    let grace_deadline = Instant::now() + GRACE;
    while Instant::now() < grace_deadline {
        let remaining = watch.scan_and_plan_targets();
        let child_now = watch.child_pid.load(Ordering::SeqCst);
        if remaining.is_empty() && (child_now <= 1 || child_exited_unreaped(child_now)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    kill_guest_group_and_exit(watch);
}

#[cfg(target_os = "macos")]
fn attach_kqueue_proc(kq: libc::c_int, pid: i32, attached: &mut BTreeSet<i32>) {
    if pid <= 1 || !attached.insert(pid) {
        return;
    }
    let ev = libc::kevent {
        ident: pid as libc::uintptr_t,
        filter: libc::EVFILT_PROC,
        flags: libc::EV_ADD | libc::EV_ENABLE | libc::EV_CLEAR,
        fflags: libc::NOTE_FORK | libc::NOTE_EXIT,
        data: 0,
        udata: std::ptr::null_mut(),
    };
    #[allow(unsafe_code)]
    // SAFETY: `ev` is a valid stack `kevent` registering `EVFILT_PROC` on `kq`.
    let rc = unsafe {
        libc::kevent(
            kq,
            &raw const ev,
            1,
            std::ptr::null_mut(),
            0,
            std::ptr::null(),
        )
    };
    if rc < 0 {
        attached.remove(&pid);
    }
}

#[cfg(target_os = "macos")]
fn run_guest_watchdog_macos(watch: &GuestWatch, usr2_rd: Option<OwnedFd>) {
    #[allow(unsafe_code)]
    // SAFETY: `kqueue(2)` takes no arguments.
    let kq_raw = unsafe { libc::kqueue() };
    if kq_raw < 0 {
        run_guest_watchdog_poll(watch, usr2_rd);
        return;
    }
    #[allow(unsafe_code)]
    // SAFETY: `kq_raw` is a freshly opened kqueue descriptor.
    let kq = unsafe {
        let _ = libc::fcntl(kq_raw, libc::F_SETFD, libc::FD_CLOEXEC);
        OwnedFd::from_raw_fd(kq_raw)
    };
    let mut changes = vec![libc::kevent {
        ident: libc::STDIN_FILENO as libc::uintptr_t,
        filter: libc::EVFILT_READ,
        flags: libc::EV_ADD | libc::EV_ENABLE,
        fflags: 0,
        data: 0,
        udata: std::ptr::null_mut(),
    }];
    if let Some(ref ufd) = usr2_rd {
        changes.push(libc::kevent {
            ident: ufd.as_raw_fd() as libc::uintptr_t,
            filter: libc::EVFILT_READ,
            flags: libc::EV_ADD | libc::EV_ENABLE,
            fflags: 0,
            data: 0,
            udata: std::ptr::null_mut(),
        });
    }
    #[allow(unsafe_code)]
    // SAFETY: `changes` points to valid `kevent` structs for registering on `kq`.
    let rc = unsafe {
        libc::kevent(
            kq.as_raw_fd(),
            changes.as_ptr(),
            changes.len() as libc::c_int,
            std::ptr::null_mut(),
            0,
            std::ptr::null(),
        )
    };
    if rc < 0 {
        drop(kq);
        run_guest_watchdog_poll(watch, usr2_rd);
        return;
    }

    let mut attached = BTreeSet::new();
    #[allow(unsafe_code)]
    // SAFETY: `kevent` is a plain C struct safe to zero-initialize.
    let mut events: [libc::kevent; 16] = unsafe { std::mem::zeroed() };
    let timeout = libc::timespec {
        tv_sec: 0,
        tv_nsec: 25_000_000,
    };
    let mut buf = [0u8; 64];
    loop {
        if watch.state.load(Ordering::SeqCst) == GUEST_DONE {
            return;
        }
        let child = watch.child_pid.load(Ordering::SeqCst) as i32;
        if child > 1 {
            attach_kqueue_proc(kq.as_raw_fd(), child, &mut attached);
            for pid in watch.scan_descendants() {
                attach_kqueue_proc(kq.as_raw_fd(), pid, &mut attached);
            }
        }
        #[allow(unsafe_code)]
        // SAFETY: `events` and `timeout` are valid stack values for `kevent`.
        let n = unsafe {
            libc::kevent(
                kq.as_raw_fd(),
                std::ptr::null(),
                0,
                events.as_mut_ptr(),
                events.len() as libc::c_int,
                &raw const timeout,
            )
        };
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        let mut saw_proc_event = false;
        for ev in &events[..n as usize] {
            let filter = ev.filter;
            let ident = ev.ident as libc::c_int;
            let flags = ev.flags;
            let fflags = ev.fflags;
            if filter == libc::EVFILT_READ && usr2_rd.as_ref().is_some_and(|u| u.as_raw_fd() == ident)
            {
                if watch.mark_immediate_kill() {
                    kill_guest_group_and_exit(watch);
                }
                return;
            } else if filter == libc::EVFILT_READ && ident == libc::STDIN_FILENO {
                #[allow(unsafe_code)]
                // SAFETY: `STDIN_FILENO` stays open for `sandbox-guest` and `buf` is valid memory.
                let r = unsafe {
                    libc::read(libc::STDIN_FILENO, buf.as_mut_ptr().cast(), buf.len())
                };
                if r == 0
                    || (r < 0
                        && std::io::Error::last_os_error().kind()
                            != std::io::ErrorKind::Interrupted)
                    || ((flags & libc::EV_EOF) != 0 && r <= 0)
                {
                    if watch.mark_parent_gone() {
                        graceful_teardown_on_parent_gone(watch);
                    }
                    return;
                }
            } else if filter == libc::EVFILT_PROC {
                saw_proc_event = true;
                if (fflags & libc::NOTE_EXIT) != 0 || (flags & libc::EV_ERROR) != 0 {
                    attached.remove(&ident);
                }
            }
        }
        if saw_proc_event {
            for pid in watch.scan_descendants() {
                attach_kqueue_proc(kq.as_raw_fd(), pid, &mut attached);
            }
        }
    }
    if watch.mark_parent_gone() {
        graceful_teardown_on_parent_gone(watch);
    }
}

fn run_guest_watchdog_poll(watch: &GuestWatch, usr2_rd: Option<OwnedFd>) {
    let mut buf = [0u8; 64];
    loop {
        if watch.state.load(Ordering::SeqCst) == GUEST_DONE {
            return;
        }
        if watch.child_pid.load(Ordering::SeqCst) > 1 {
            let _ = watch.scan_descendants();
        }
        let mut pfds = [
            libc::pollfd {
                fd: libc::STDIN_FILENO,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: usr2_rd.as_ref().map_or(-1, AsRawFd::as_raw_fd),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let nfds: libc::nfds_t = if usr2_rd.is_some() { 2 } else { 1 };
        #[allow(unsafe_code)]
        // SAFETY: `pfds` holds `nfds` valid `pollfd` entries.
        let rc = unsafe { libc::poll(pfds.as_mut_ptr(), nfds, 25) };
        if rc < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if rc == 0 {
            continue;
        }
        if usr2_rd.is_some() && pfds[1].revents != 0 {
            if watch.mark_immediate_kill() {
                kill_guest_group_and_exit(watch);
            }
            return;
        }
        if pfds[0].revents != 0 {
            let revents = pfds[0].revents;
            let eof = if (revents & libc::POLLIN) != 0 {
                #[allow(unsafe_code)]
                // SAFETY: `STDIN_FILENO` stays open for `sandbox-guest` and `buf` is valid memory.
                let n = unsafe {
                    libc::read(libc::STDIN_FILENO, buf.as_mut_ptr().cast(), buf.len())
                };
                n == 0
                    || (n < 0
                        && std::io::Error::last_os_error().kind()
                            != std::io::ErrorKind::Interrupted)
            } else {
                (revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)) != 0
            };
            if eof {
                if watch.mark_parent_gone() {
                    graceful_teardown_on_parent_gone(watch);
                }
                return;
            }
        }
    }
    if watch.mark_parent_gone() {
        graceful_teardown_on_parent_gone(watch);
    }
}

/// Spawns a background watchdog monitoring `stdin` EOF (parent death), `SIGUSR2` (immediate
/// teardown from `sandbox-run`), and live descendants (`kqueue` `EVFILT_PROC` + `proc_listchildpids`
/// on macOS; `/proc` + subreaper walk on Linux).
fn start_guest_stdin_watchdog(watch: Arc<GuestWatch>, usr2_rd: Option<OwnedFd>) {
    let _ = std::thread::Builder::new()
        .name("sandbox-guest stdin watchdog".into())
        .spawn(move || {
            #[cfg(target_os = "macos")]
            run_guest_watchdog_macos(&watch, usr2_rd);
            #[cfg(not(target_os = "macos"))]
            run_guest_watchdog_poll(&watch, usr2_rd);
        });
}

fn spawn_watched(
    command: &mut std::process::Command,
    watch: &GuestWatch,
) -> std::io::Result<std::process::Output> {
    if watch.stopping() {
        kill_guest_group_and_exit(watch);
    }
    let mut child = command.spawn()?;
    let pid = child.id();
    watch.child_pid.store(pid, Ordering::SeqCst);
    let _ = watch.scan_descendants();
    if watch.stopping() {
        kill_guest_group_and_exit(watch);
    }
    drop(child.stdin.take());
    let output = child.wait_with_output();
    watch.child_pid.store(0, Ordering::SeqCst);
    if watch.stopping() {
        kill_guest_group_and_exit(watch);
    }
    // At normal command completion (even `exit 0`), kill any surviving `setsid` daemons,
    // `set -m` job-control children, or background descendants before returning the receipt.
    watch.kill_surviving_descendants();
    if watch.stopping() {
        kill_guest_group_and_exit(watch);
    }
    output
}

/// `sandbox-guest <run folder>`: the guest's runner behind the fence. It reads one request from its pipe (a tag, then
/// the program's name and its arguments, each ended by a zero byte but the last), runs that program of the run's folder
/// with the folder as its working folder and no environment, and answers the tag and the receipt.
pub fn guest(run: &str, shell: bool) -> ExitCode {
    let mut request = Vec::new();
    {
        let mut input = std::io::stdin().lock();
        loop {
            let mut header = [0u8; FRAME_HEADER];
            if input.read_exact(&mut header).is_err() {
                return ExitCode::from(1);
            }
            let len = u32::from_le_bytes([header[0], header[1], header[2], header[3]]) as usize;
            let at = request.len();
            request.resize(at + len, 0);
            if len > FRAME_BYTES as usize || input.read_exact(&mut request[at..]).is_err() {
                return ExitCode::from(1);
            }
            if header[4] == 0 {
                break;
            }
        }
    }
    if request.len() < 16 {
        return ExitCode::from(1);
    }
    ensure_own_process_group();
    let (watch, usr2_rd) = GuestWatch::new(shell);
    let watch = Arc::new(watch);
    start_guest_stdin_watchdog(Arc::clone(&watch), usr2_rd);
    let (tag, message) = request.split_at(16);
    let words: Vec<String> = message.split(|b| *b == 0).map(|w| String::from_utf8_lossy(w).into_owned()).collect();
    let receipt = if shell {
        run_shell(Path::new(run), &words, &watch)
    } else {
        run_one(Path::new(run), &words, &watch)
    };
    if !watch.finish_cleanly() {
        kill_guest_group_and_exit(&watch);
    }
    let mut out = std::io::stdout().lock();
    let sent = out.write_all(&frames(&[tag, receipt.to_string().as_bytes()].concat(), FRAME_BYTES)).and_then(|()| out.flush());
    if sent.is_ok() { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

/// The shell mode's run: the words are how many lines to keep, the command line and its `NAME=value` pairs; the
/// system's `sh` runs the line in the run's folder with those pairs alone (and the system's `PATH` if none names one).
fn run_shell(run: &Path, words: &[String], watch: &GuestWatch) -> serde_json::Value {
    let [keep, line, pairs @ ..] = words else {
        return json!({"exit": null, "last": "no command line was named", "out": [], "err": []});
    };
    let keep: usize = keep.parse().unwrap_or(20);
    let sh = std::fs::canonicalize("/bin/sh").unwrap_or_else(|_| PathBuf::from("/bin/sh"));
    let piped = std::process::Stdio::piped;
    let mut command = std::process::Command::new(sh);
    command.arg("-c").arg(line).env_clear().current_dir(run).stdin(piped()).stdout(piped()).stderr(piped());
    if !pairs.iter().any(|p| p.starts_with("PATH=")) {
        command.env("PATH", "/usr/local/bin:/usr/bin:/bin");
    }
    #[cfg(target_os = "macos")]
    if let Some(token) = watch.run_token()
        && !pairs.iter().any(|p| p.starts_with("ONEIRON_SANDBOX_RUN_TOKEN="))
    {
        command.env("ONEIRON_SANDBOX_RUN_TOKEN", token);
    }
    for pair in pairs {
        if let Some((name, value)) = pair.split_once('=') {
            command.env(name, value);
        }
    }
    let output = spawn_watched(&mut command, watch);
    let kept = |bytes: &[u8]| {
        let text = String::from_utf8_lossy(bytes);
        let lines: Vec<String> = text.lines().map(|l| l.chars().take(LINE_CHARS).collect()).collect();
        lines[lines.len().saturating_sub(keep)..].to_vec()
    };
    match output {
        Ok(output) => {
            let last = |bytes: &[u8]| String::from_utf8_lossy(bytes).lines().rev().find(|l| !l.trim().is_empty()).map(|l| l.chars().take(LINE_CHARS).collect::<String>());
            let mut line = last(&output.stdout).or_else(|| last(&output.stderr)).unwrap_or_default();
            let exit = output.status.code().map_or_else(|| json!(format!("signal: {}", output.status)), |c| json!(c));
            let mut out = kept(&output.stdout);
            // a command that failed after the fence refused an access: its receipt names the first one, last
            if let Some(refused) = first_refused(&output.stderr).filter(|_| output.status.code() != Some(0)) {
                line = format!("{FENCE_REFUSED}: {refused}");
                out.push(line.clone());
            }
            json!({"exit": exit, "last": line, "out": out, "err": kept(&output.stderr)})
        }
        Err(e) => json!({"exit": null, "last": format!("sh was not started: {e}"), "out": [], "err": [format!("sh was not started: {e}")]}),
    }
}

/// The word of the line a failed command's receipt adds when an access was refused (row
/// fence-runs-toolchain-and-seat-scratch).
pub const FENCE_REFUSED: &str = "host.fence.refused";

/// What a refused access reads as in an error output: Landlock's refusal, the system-call filter's, and a write to a
/// folder that is only read.
const REFUSALS: [&str; 4] = ["Permission denied", "Operation not permitted", "Function not implemented", "Read-only file system"];

/// The first line of an error output that tells of a refused access (the path and the access, as the program said
/// it); none when no line does.
pub(crate) fn first_refused(err: &[u8]) -> Option<String> {
    String::from_utf8_lossy(err).lines().find(|l| REFUSALS.iter().any(|r| l.contains(r))).map(|l| l.chars().take(LINE_CHARS).collect())
}

fn run_one(run: &Path, words: &[String], watch: &GuestWatch) -> serde_json::Value {
    let Some((command, args)) = words.split_first().filter(|(c, _)| plain(c)) else {
        return json!({"exit": null, "last": format!("{COMMAND_NOT_IN_RUN}: no program of the run's folder was named")});
    };
    // Its input is a pipe closed at once: behind the fence there is no `/dev/null` to open.
    let piped = std::process::Stdio::piped;
    let mut cmd = std::process::Command::new(run.join(command));
    cmd.args(args).env_clear().current_dir(run).stdin(piped()).stdout(piped()).stderr(piped());
    let output = spawn_watched(&mut cmd, watch);
    match output {
        Ok(output) => {
            let last = |bytes: &[u8]| String::from_utf8_lossy(bytes).lines().rev().find(|l| !l.trim().is_empty()).map(str::to_string);
            let line = last(&output.stdout).or_else(|| last(&output.stderr)).unwrap_or_default();
            let exit = output.status.code().map_or_else(|| json!(format!("signal: {}", output.status)), |c| json!(c));
            json!({"exit": exit, "last": line})
        }
        Err(e) => json!({"exit": null, "last": format!("{command} was not started: {e}")}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    static CLI_GUARD_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn cli_signal_guard_handles_signal_before_and_after_bind() {
        let _lock = CLI_GUARD_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // 1. Signal arriving before `bind` (e.g. during `supervisor.start`): watcher must NOT
        // exit prematurely when `target` is still `None`, and subsequent `bind` must report it.
        let guard = CliSignalGuard::install(None);
        let supervisor = Arc::new(Supervisor::new(vec![], vec![]));
        let grant = Id::of(
            Purpose::new("test.sandbox_run.signal_before_bind"),
            &[b"1"],
        );

        handle_termination_signal(libc::SIGTERM);
        std::thread::sleep(Duration::from_millis(20));
        assert!(
            guard.watcher.as_ref().is_some_and(|w| !w.is_finished()),
            "signal watcher must not exit permanently when signal arrives before bind"
        );
        assert_eq!(guard.stopped(), Some(StopReason::Signaled(libc::SIGTERM)));
        assert_eq!(
            guard.bind(Arc::clone(&supervisor), grant, 0),
            Some(StopReason::Signaled(libc::SIGTERM))
        );
        drop(guard);

        // 2. Signal arriving after `bind`: watcher revokes `grant` on `supervisor` before `drop`
        // finishes joining it.
        let dir = tempfile::tempdir().expect("tempdir");
        let dummy = dir.path().join("prog");
        std::fs::write(&dummy, b"test").expect("write dummy");
        let runner = PinnedBuild {
            hash: ContentHash::of(b"test"),
            program: dummy,
            args: vec![],
        };
        let supervisor = Arc::new(Supervisor::new(
            vec![runner.clone()],
            vec![Fence::process()],
        ));
        let grant = Id::of(
            Purpose::new("test.sandbox_run.signal_after_bind"),
            &[b"2"],
        );
        let guard = CliSignalGuard::install(None);
        assert_eq!(guard.bind(Arc::clone(&supervisor), grant, 0), None);
        handle_termination_signal(libc::SIGTERM);
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while guard
            .target
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
        {
            assert!(
                std::time::Instant::now() < deadline,
                "signal watcher did not consume bound target"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(guard);
        let spec = ChildSpec {
            policy: ChildPolicy::Organ,
            build: runner.hash,
            fence: PROCESS_FENCE,
            grant,
            budget: budget(),
        };
        let err = match supervisor.start(&spec) {
            Ok(_) => panic!("grant must already be revoked after bound signal"),
            Err(err) => err,
        };
        assert_eq!(err.word, crate::child::CHILD_REVOKED);
    }

    #[test]
    fn cli_signal_guard_revokes_on_host_fd_eof_before_and_after_bind() {
        let _lock = CLI_GUARD_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // 1. Host pipe EOF before `bind`: watcher marks `HostGone` and keeps waiting until drop.
        let (rd, wr) = make_host_death_pipe().expect("host death pipe");
        let guard = CliSignalGuard::install(Some(rd));
        let supervisor = Arc::new(Supervisor::new(vec![], vec![]));
        let grant = Id::of(
            Purpose::new("test.sandbox_run.host_fd_before_bind"),
            &[b"1"],
        );
        drop(wr);
        let deadline = Instant::now() + Duration::from_secs(2);
        while guard.stopped().is_none() {
            assert!(Instant::now() < deadline, "host_fd EOF not observed");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(guard.stopped(), Some(StopReason::HostGone));
        assert!(
            guard.watcher.as_ref().is_some_and(|w| !w.is_finished()),
            "watcher must stay alive until guard drop even after host_fd EOF"
        );
        assert_eq!(
            guard.bind(Arc::clone(&supervisor), grant, 0),
            Some(StopReason::HostGone)
        );
        drop(guard);

        // 2. Host pipe EOF after `bind`: watcher revokes the bound grant immediately.
        let dir = tempfile::tempdir().expect("tempdir");
        let dummy = dir.path().join("prog");
        std::fs::write(&dummy, b"test").expect("write dummy");
        let runner = PinnedBuild {
            hash: ContentHash::of(b"test"),
            program: dummy,
            args: vec![],
        };
        let supervisor = Arc::new(Supervisor::new(
            vec![runner.clone()],
            vec![Fence::process()],
        ));
        let grant = Id::of(
            Purpose::new("test.sandbox_run.host_fd_after_bind"),
            &[b"2"],
        );
        let (rd, wr) = make_host_death_pipe().expect("host death pipe");
        let guard = CliSignalGuard::install(Some(rd));
        assert_eq!(guard.bind(Arc::clone(&supervisor), grant, 0), None);
        drop(wr);
        let deadline = Instant::now() + Duration::from_secs(2);
        while guard
            .target
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
        {
            assert!(
                Instant::now() < deadline,
                "watcher did not revoke target on host_fd EOF"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(guard);
        let spec = ChildSpec {
            policy: ChildPolicy::Organ,
            build: runner.hash,
            fence: PROCESS_FENCE,
            grant,
            budget: budget(),
        };
        let err = match supervisor.start(&spec) {
            Ok(_) => panic!("grant must already be revoked after host_fd EOF"),
            Err(err) => err,
        };
        assert_eq!(err.word, crate::child::CHILD_REVOKED);
    }

    #[test]
    fn host_fd_flag_parsing_accepts_stdin_and_high_fds_and_rejects_invalid() {
        assert_eq!(parse_host_fd_arg("0"), Some(0));
        assert_eq!(parse_host_fd_arg("3"), Some(3));
        assert_eq!(parse_host_fd_arg("42"), Some(42));
        assert_eq!(parse_host_fd_arg("1"), None);
        assert_eq!(parse_host_fd_arg("2"), None);
        assert_eq!(parse_host_fd_arg("-1"), None);
        assert_eq!(parse_host_fd_arg("abc"), None);

        let parsed = shell_args(&["--host-fd", "5", "/tmp", "echo ok"], None).expect("valid");
        assert_eq!(parsed.host_fd, Some(5));
        assert!(shell_args(&["--host-fd", "1", "/tmp", "echo ok"], None).is_none());
        assert!(
            shell_args(&["--host-fd", "5", "/tmp", "echo ok"], Some(3)).is_none(),
            "duplicate --host-fd must be rejected"
        );
    }

    #[test]
    fn descendant_filter_never_targets_protected_stale_or_reused_pids_or_kill_minus_one() {
        let run_start = ProcStartTime {
            sec: 1_700_000_000,
            usec: 500_000,
        };
        let boundary = KillBoundary {
            self_pid: 200,
            self_pgid: 200,
            host_pid: Some(100),
            host_pgid: Some(100),
            run_start,
        };
        let mut state = DescendantState::new(boundary);

        let newer = ProcStartTime {
            sec: 1_700_000_000,
            usec: 600_000,
        };
        let older = ProcStartTime {
            sec: 1_700_000_000,
            usec: 400_000,
        };

        // Protected / invalid / stale entries must be rejected immediately on observe.
        for bad in [
            ObservedProc { pid: -1, ppid: 0, pgid: -1, start: newer, zombie: false },
            ObservedProc { pid: 0, ppid: 0, pgid: 0, start: newer, zombie: false },
            ObservedProc { pid: 1, ppid: 0, pgid: 1, start: newer, zombie: false },
            ObservedProc { pid: 200, ppid: 100, pgid: 200, start: newer, zombie: false },
            ObservedProc { pid: 100, ppid: 1, pgid: 100, start: newer, zombie: false },
            ObservedProc { pid: 300, ppid: 200, pgid: 300, start: older, zombie: false },
        ] {
            assert!(!state.observe(bad), "must reject {bad:?}");
        }
        assert!(SafeKillTarget::pgid(&boundary, -1).is_none());
        assert!(SafeKillTarget::pgid(&boundary, 0).is_none());
        assert!(SafeKillTarget::pgid(&boundary, 1).is_none());
        assert!(SafeKillTarget::pgid(&boundary, 100).is_none());
        assert!(SafeKillTarget::pgid(&boundary, 200).is_none());

        // Real setsid daemon (own PGID 401), job-control child (PGID 402), background child in
        // self_pgid (PID 403, PGID 200), a PID that will be reused (PID 404), and a PGID that
        // will later collide with a stale process (PID 405, PGID 405).
        let mk = |pid, ppid, pgid, start| ObservedProc {
            pid,
            ppid,
            pgid,
            start,
            zombie: false,
        };
        let setsid_proc = mk(401, 1, 401, newer);
        let job_proc = mk(402, 200, 402, newer);
        let same_grp_proc = mk(403, 200, 200, newer);
        let reused_orig = mk(404, 200, 404, newer);
        let stale_pgid_proc = mk(405, 200, 405, newer);
        for p in [
            setsid_proc,
            job_proc,
            same_grp_proc,
            reused_orig,
            stale_pgid_proc,
        ] {
            assert!(state.observe(p));
        }

        // At teardown time:
        // - 404 was recycled into a newer unrelated process incarnation (`usec: 999_999`) -> must NOT be killed!
        // - PGID 405 now also contains an older/unrelated process (PID 999, `older`) -> `-405` must NOT be sent!
        // - PGID 401 spawned grandchild 411 still in PGID 401.
        let grandchild = mk(411, 401, 401, newer);
        let recycled_404 = mk(
            404,
            1,
            404,
            ProcStartTime {
                sec: 1_700_000_001,
                usec: 999_999,
            },
        );
        let unrelated_in_405 = mk(999, 1, 405, older);

        let live_table: BTreeMap<i32, ObservedProc> = [
            (401, setsid_proc),
            (402, job_proc),
            (403, same_grp_proc),
            (404, recycled_404),
            (405, stale_pgid_proc),
            (411, grandchild),
            (999, unrelated_in_405),
        ]
        .into_iter()
        .collect();

        let targets = state.plan_targets(
            |pid| live_table.get(&pid).copied(),
            |pgid| {
                Some(
                    live_table
                        .values()
                        .copied()
                        .filter(|p| p.pgid == pgid)
                        .collect(),
                )
            },
        );
        let raw_args: Vec<libc::pid_t> = targets.iter().map(|t| t.raw_kill_arg()).collect();

        assert!(
            raw_args.contains(&-401),
            "must signal setsid PGID -401: {raw_args:?}"
        );
        assert!(
            raw_args.contains(&-402),
            "must signal job-control PGID -402: {raw_args:?}"
        );
        assert!(
            raw_args.contains(&401) && raw_args.contains(&411),
            "must signal setsid members: {raw_args:?}"
        );
        assert!(
            raw_args.contains(&402),
            "must signal job-control PID: {raw_args:?}"
        );
        assert!(
            raw_args.contains(&403),
            "must signal same-group child PID 403 without -200: {raw_args:?}"
        );
        assert!(
            raw_args.contains(&405),
            "must still signal verified PID 405 individually: {raw_args:?}"
        );

        for forbidden in [-1, 0, 1, -100, 100, -200, 200, 300, -404, 404, -405, 999] {
            assert!(
                !raw_args.contains(&forbidden),
                "forbidden kill target {forbidden} emitted in {raw_args:?}"
            );
        }
    }

    #[test]
    fn kern_procargs2_env_parser_matches_only_env_entries() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&2i32.to_ne_bytes()); // argc = 2
        buf.extend_from_slice(b"/bin/sh\0\0\0"); // exec_path + NUL padding
        buf.extend_from_slice(b"sh\0"); // argv[0]
        buf.extend_from_slice(b"ONEIRON_SANDBOX_RUN_TOKEN=decoy\0"); // argv[1]
        buf.extend_from_slice(b"PATH=/usr/bin:/bin\0"); // env[0]
        buf.extend_from_slice(b"ONEIRON_SANDBOX_RUN_TOKEN=real1234\0"); // env[1]
        buf.push(0);

        assert!(kern_procargs2_has_env(
            &buf,
            b"ONEIRON_SANDBOX_RUN_TOKEN=real1234"
        ));
        assert!(
            !kern_procargs2_has_env(&buf, b"ONEIRON_SANDBOX_RUN_TOKEN=decoy"),
            "argv entry must never match as an environment variable"
        );
        assert!(!kern_procargs2_has_env(&buf, b"ONEIRON_SANDBOX_RUN_TOKEN=real123"));
        assert!(!kern_procargs2_has_env(&buf[..3], b"PATH=/usr/bin:/bin"));
    }

    proptest! {
        #[test]
        fn descendant_plan_never_targets_boundary_stale_reused_or_minus_one(
            self_pid in 2i32..5000,
            self_pgid in 2i32..5000,
            host_pid in prop::option::of(2i32..5000),
            host_pgid in prop::option::of(2i32..5000),
            run_sec in 100u64..1000,
            run_usec in 0u64..1_000_000,
            candidates in prop::collection::vec(
                (-5i32..5000, -5i32..5000, 50u64..1050, 0u64..1_000_000, any::<bool>(), any::<bool>()),
                0..24
            ),
        ) {
            let run_start = ProcStartTime { sec: run_sec, usec: run_usec };
            let boundary = KillBoundary {
                self_pid,
                self_pgid,
                host_pid,
                host_pgid,
                run_start,
            };
            let mut state = DescendantState::new(boundary);
            let mut live: BTreeMap<i32, ObservedProc> = BTreeMap::new();
            let mut reused_pids = BTreeSet::new();
            for (pid, pgid, sec, usec, zombie, reused) in candidates {
                let start = ProcStartTime { sec, usec };
                let observed = ObservedProc { pid, ppid: self_pid, pgid, start, zombie };
                let _ = state.observe(observed);
                let live_start = if reused {
                    if boundary.is_pid_allowed(pid) && start >= run_start {
                        reused_pids.insert(pid);
                    }
                    ProcStartTime { sec: sec.saturating_add(1), usec }
                } else {
                    reused_pids.remove(&pid);
                    start
                };
                live.insert(pid, ObservedProc { start: live_start, ..observed });
            }

            let targets = state.plan_targets(
                |pid| live.get(&pid).copied(),
                |pgid| Some(live.values().copied().filter(|p| p.pgid == pgid).collect()),
            );

            for target in targets {
                let arg = target.raw_kill_arg();
                prop_assert_ne!(arg, -1);
                prop_assert_ne!(arg, 0);
                prop_assert_ne!(arg, 1);
                prop_assert_ne!(arg, self_pid);
                prop_assert_ne!(arg, -self_pgid);
                prop_assert_ne!(arg, -self_pid);
                if let Some(hp) = host_pid {
                    prop_assert_ne!(arg, hp);
                    prop_assert_ne!(arg, -hp);
                }
                if let Some(hpg) = host_pgid {
                    prop_assert_ne!(arg, -hpg);
                }
                if arg > 1 {
                    prop_assert!(!reused_pids.contains(&arg));
                    let proc_info = live.get(&arg).expect("targeted PID must exist in live map");
                    prop_assert!(proc_info.start >= run_start);
                    prop_assert!(!proc_info.zombie);
                } else {
                    let pgid = -arg;
                    prop_assert!(!reused_pids.contains(&pgid));
                    let members: Vec<ObservedProc> =
                        live.values().copied().filter(|p| p.pgid == pgid).collect();
                    prop_assert!(!members.is_empty());
                    let all_safe = members.iter().all(|m| {
                        !reused_pids.contains(&m.pid)
                            && boundary.is_pid_allowed(m.pid)
                            && m.start >= run_start
                    });
                    prop_assert!(all_safe);
                }
            }
        }
    }
}
