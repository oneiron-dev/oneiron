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
//!   host-node sandbox-run --sh [--plain] [--keep <n>] [--memory-bytes <n>] [--admit <set>] [--carry <words>] <run folder> <command line> [<NAME=value>...]
//!
//! One line of JSON: `{"fence", "command", "exit", "last"}`; exit 0 when the command ran (whatever its own exit),
//! 3 with the refusal's word when nothing ran, 2 for a usage.
//!
//! THE SHELL MODE (row program-run-fenced): `--sh` runs one command line with the system's `sh -c` behind the same
//! fence, the run's folder its working folder (a worktree: `program.run` of a seat, and the landing's done command on
//! the merged tree), with the given pairs and the admitted Cargo/test token counts (`PATH` defaults to the system's). Its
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
    ChildBudget, ChildPolicy, ChildSpec, Fence, FenceRecord, PROCESS_FENCE, PinnedBuild,
    Supervisor, UnfencedTracking,
};
use crate::outside::job_journal::LocalSlot;
use crate::pool::booking::{Compile, Policy, StartKind, WEDGED};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_pack::organ::{FRAME_HEADER, frames};
use core_pack_api::ContentHash;
use serde_json::json;
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::num::NonZeroU64;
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
    ChildBudget {
        step: Duration::from_secs(600),
        answer_bytes: 1 << 16,
        frame_bytes: FRAME_BYTES,
        memory_bytes: 4 << 30,
        processes: 64,
        descriptors: 256,
        setting: RUN_BUDGET,
    }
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
        let Ok(real) = std::fs::canonicalize(folder) else {
            continue;
        };
        if !roots.iter().any(|root| real.starts_with(root)) {
            roots.push(real);
        }
    }
    roots
}

fn refused(refusal: &Refusal) -> ExitCode {
    println!(
        "{}",
        json!({"refused": refusal.word.as_str(), "why": refusal.why})
    );
    eprintln!("{}: {}", refusal.word, refusal.why);
    ExitCode::from(3)
}

/// The bounds of a command line of the shell mode: the run's own, with no deadline of its own (a done command takes
/// what it takes; a day is the bound of the step) and room for its kept lines.
fn shell_budget() -> ChildBudget {
    ChildBudget {
        step: Duration::from_secs(24 * 3600),
        answer_bytes: 1 << 20,
        ..budget()
    }
}

/// The longest kept line of the shell mode, in characters.
const LINE_CHARS: usize = 4000;

/// Internal leading request token sent by `sandbox-run` to `sandbox-guest` ONLY when
/// `responsibility_spawnattrs_setdisclaim` succeeded and was verified on `sandbox-guest`.
/// Starts with `/` so it can never collide with `keep` (decimal digits) or `plain(command)`.
const DISCLAIMED_REQUEST_PREFIX: &str = "/disclaimed";

/// The token that asks the guest to copy what the command prints to its own error output as it prints it (a kept job's
/// run, `--live`). It stands where [`DISCLAIMED_REQUEST_PREFIX`] does, after it when both are sent.
const LIVE_REQUEST_PREFIX: &str = "/live";

/// The fence a run of `--sh` goes behind on this machine.
#[cfg(target_os = "macos")]
pub(crate) const RUN_FENCE: Name = SEATBELT_RUN_FENCE;
#[cfg(not(target_os = "macos"))]
pub(crate) const RUN_FENCE: Name = LANDLOCK_RUN_FENCE;

/// What `--sh` asks: print plainly, how many last lines to keep, the run's folder, the line and its pairs.
struct Shell<'a> {
    plain: bool,
    keep: usize,
    memory_bytes: Option<NonZeroU64>,
    run: &'a str,
    line: &'a str,
    pairs: &'a [&'a str],
    admit: Admitted,
    carry: Carriage,
    host_fd: Option<libc::c_int>,
    disclaim_responsibility: bool,
    /// Copy what the command prints to the error output as it prints it.
    live: bool,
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
                Some(("tmp", at)) if at.starts_with('/') && carry.scratch.is_none() => {
                    carry.scratch = Some(PathBuf::from(at))
                }
                _ => return None,
            }
        }
        Some(carry)
    }

    pub fn is_empty(&self) -> bool {
        !self.git
            && self.doors.is_empty()
            && self.keys.is_empty()
            && self.tools.is_empty()
            && self.scratch.is_none()
    }
}

use crate::outside::job_journal::volume::{Workspace, WorkspaceReport};

/// Separate receipt so ordinary shell receipts retain their exact wire form.
#[derive(Clone, Debug)]
pub struct WorkspaceReceipt {
    pub shell: ShellReceipt,
    pub workspace: WorkspaceReport,
}

impl WorkspaceReceipt {
    pub fn json(&self, command: &str) -> serde_json::Value {
        let mut report = shell_receipt_json(&self.shell, command);
        report["workspace"] = json!(&self.workspace);
        report
    }
}

impl Carriage {
    /// The Linux fence already binds a fresh private /tmp before entering each
    /// guest's mount namespace. Bind only this slot's run directory, not the
    /// parent containing seeds. Keep toolchains read-only; no shared git writes.
    pub fn run_workspace(
        &self,
        workspace: &mut Workspace,
        line: &str,
        pairs: &[&str],
        keep: usize,
    ) -> Result<WorkspaceReceipt, Refusal> {
        let refusal = |e: std::io::Error| {
            Refusal::new(crate::child::FENCE_NOT_PROVED, format!("workspace: {e}"))
        };
        let run = workspace.start_build().map_err(refusal)?;
        let carry = Self {
            scratch: Some(run.clone()),
            tools: self.tools.clone(),
            ..Self::default()
        };
        #[cfg(target_os = "linux")]
        let mount = Path::new("/tmp");
        #[cfg(not(target_os = "linux"))]
        let mount = run.as_path();
        let env = [
            ("HOME", "home"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_CACHE_HOME", "cache"),
            ("CARGO_HOME", "home/cargo"),
            ("RUSTUP_HOME", "home/rustup"),
            ("CARGO_TARGET_DIR", "target"),
            ("TMPDIR", "scratch"),
        ]
        .map(|(name, dir)| format!("{name}={}", mount.join(dir).display()));
        let pairs: Vec<_> = pairs
            .iter()
            .copied()
            .chain(env.iter().map(String::as_str))
            .collect();
        let result = fenced_shell_carrying_inner(
            &run.join("src"),
            line,
            &pairs,
            keep,
            &Admitted::default(),
            &carry,
            false,
            None,
            false,
            None,
            Some(&mount.join("src")),
        );
        workspace.checkpoint().map_err(refusal)?;
        match result {
            Ok(shell) => Ok(WorkspaceReceipt {
                shell,
                workspace: workspace.report().clone(),
            }),
            Err(ShellRunError::Refused(reason)) => Err(reason),
            Err(ShellRunError::Stopped(_)) => unreachable!("no signal guard"),
        }
    }
}

/// The git folder the worktree `run` commits into, read by the host before the fence: (what is read, what is
/// written, its name for the receipt); none when the run's folder is no git tree or its git folder lies inside it.
fn git_folder(run: &Path) -> Option<(PathBuf, Vec<PathBuf>, String)> {
    let output = std::process::Command::new("git")
        .args([
            "rev-parse",
            "--path-format=absolute",
            "--git-dir",
            "--git-common-dir",
        ])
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
        writes.extend(
            ["objects", "refs", "logs"]
                .iter()
                .map(|part| common.join(part))
                .filter(|p| p.is_dir()),
        );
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
                Some(("read", folder)) if folder.starts_with('/') => {
                    set.reads.push(PathBuf::from(folder))
                }
                Some(("write", folder)) if folder.starts_with('/') => {
                    set.writes.push(PathBuf::from(folder))
                }
                Some(("sockets", "local")) => set.sockets = true,
                Some(("tmp", folder)) if folder.starts_with('/') && set.tmp.is_none() => {
                    set.tmp = Some(PathBuf::from(folder))
                }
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
        reads
            .chain(writes)
            .chain(tmp)
            .chain(self.sockets.then(|| "sockets:local".to_string()))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The budget of a run the Owner widened: a build's (a compiler's threads, its address space and its files).
fn admitted_budget() -> ChildBudget {
    ChildBudget {
        memory_bytes: 64 << 30,
        processes: 1024,
        descriptors: 4096,
        ..shell_budget()
    }
}

/// Apply the limit after selecting the host's ordinary or admitted shell budget.
fn with_memory_cap(mut budget: ChildBudget, memory_bytes: Option<NonZeroU64>) -> ChildBudget {
    if let Some(cap) = memory_bytes.map(NonZeroU64::get) {
        budget.memory_bytes = budget.memory_bytes.min(cap);
    }
    budget
}

fn parse_host_fd_arg(value: &str) -> Option<libc::c_int> {
    let fd: libc::c_int = value.parse().ok()?;
    (fd == libc::STDIN_FILENO || fd >= 3).then_some(fd)
}

#[cfg(test)]
fn shell_args<'a>(rest: &'a [&'a str], initial_host_fd: Option<libc::c_int>) -> Option<Shell<'a>> {
    shell_args_with_disclaim(rest, initial_host_fd, false)
}

fn shell_args_with_disclaim<'a>(
    rest: &'a [&'a str],
    initial_host_fd: Option<libc::c_int>,
    initial_disclaim: bool,
) -> Option<Shell<'a>> {
    let mut shell = Shell {
        plain: false,
        keep: 20,
        memory_bytes: None,
        run: "",
        line: "",
        pairs: &[],
        admit: Admitted::default(),
        carry: Carriage::default(),
        host_fd: initial_host_fd,
        disclaim_responsibility: initial_disclaim,
        live: false,
    };
    let mut rest = rest;
    loop {
        match rest {
            ["--plain", more @ ..] => {
                shell.plain = true;
                rest = more;
            }
            ["--disclaim-responsibility", more @ ..] => {
                shell.disclaim_responsibility = true;
                rest = more;
            }
            ["--live", more @ ..] => {
                shell.live = true;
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
            ["--memory-bytes", n, more @ ..] => {
                if shell.memory_bytes.is_some() {
                    return None;
                }
                shell.memory_bytes = Some(n.parse().ok()?);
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
                return pairs
                    .iter()
                    .all(|p| {
                        p.split_once('=')
                            .is_some_and(|(name, _)| !name.is_empty() && !name.contains('\0'))
                    })
                    .then_some(shell);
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
pub fn fenced_shell(
    run: &Path,
    line: &str,
    pairs: &[&str],
    keep: usize,
    admit: &Admitted,
) -> Result<ShellReceipt, Refusal> {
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
            let self_pid = std::process::id() as libc::pid_t;
            #[allow(unsafe_code)]
            // SAFETY: getpgrp takes no arguments.
            let self_pgid = unsafe { libc::getpgrp() };
            #[allow(unsafe_code)]
            // SAFETY: getppid takes no arguments.
            let raw_ppid = unsafe { libc::getppid() };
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
        direct_child: bool,
    }

    /// Proof that a process observation came from an explicit verified discovery path rather than
    /// a blind re-check of a previously tracked PID or stale PGID.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum VerifiedDiscovery {
        /// Direct child of `boundary.self_pid` (`info.ppid == self_pid`).
        DirectChildOfSelf,
        /// Direct child of a currently verified live tracked parent (`info.ppid == parent_pid`).
        ChildOfVerifiedParent,
        /// Member of a process group backed by at least one currently verified live tracked member.
        MemberOfVerifiedLivePgid,
        /// Live peer inside a confirmed `EPERM`-isolated Seatbelt sandbox (`kill(getppid(), 0)`
        /// failed with `EPERM`, `kill(pid, 0) == 0`, and `uid == my_euid`).
        #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
        SameSandboxPeer,
        /// Live process carrying this run's 128-bit random `ONEIRON_SANDBOX_RUN_TOKEN` env var.
        #[cfg(target_os = "macos")]
        RunToken,
        /// Live process whose macOS responsible PID equals a verified disclaimed guest root
        /// (`responsibility_spawnattrs_setdisclaim` succeeded and verified, `uid == my_euid`,
        /// `start >= run_start`, start time re-verified against PID reuse).
        #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
        ResponsibleProcess,
    }

    /// Result of re-verifying every tracked PID against live process state and pruning dead or
    /// reused PIDs and unbacked PGIDs.
    #[derive(Debug)]
    pub(crate) struct VerifiedTrackedSnapshot {
        pub live_pids: Vec<i32>,
        pub live_pgids: BTreeSet<i32>,
        pub dropped_pids: BTreeSet<i32>,
    }

    /// Pure tracked descendant set (PIDs with recorded start times, plus verified live descendant PGIDs).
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

        /// Records a newly discovered descendant if allowed by [`KillBoundary`] and
        /// `start >= run_start`.
        ///
        /// NEVER silently overwrites an existing tracked PID with a DIFFERENT `start` time (which
        /// would adopt an unrelated owner process that reused an exited descendant's PID). Only
        /// [`Self::observe_verified`] may record a new incarnation for a PID that was previously
        /// tracked.
        #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
        pub(crate) fn observe(&mut self, info: ObservedProc) -> bool {
            if !self.boundary.is_pid_allowed(info.pid) || info.start < self.boundary.run_start {
                return false;
            }
            match self.tracked.get_mut(&info.pid) {
                Some(existing) if existing.start == info.start => {
                    existing.pgid = info.pgid;
                    if !info.zombie && self.boundary.is_pgid_allowed(info.pgid) {
                        self.pgids.insert(info.pgid);
                    }
                    false
                }
                Some(_) => false,
                None => {
                    self.tracked.insert(
                        info.pid,
                        TrackedEntry {
                            start: info.start,
                            pgid: info.pgid,
                            direct_child: false,
                        },
                    );
                    if !info.zombie && self.boundary.is_pgid_allowed(info.pgid) {
                        self.pgids.insert(info.pgid);
                    }
                    true
                }
            }
        }

        /// Records a descendant from an explicit [`VerifiedDiscovery`] path (e.g., child of a
        /// verified live parent or `kill(pid, 0) == 0` peer under confirmed `EPERM` isolation).
        /// Returns `true` if this PID incarnation was newly recorded.
        pub(crate) fn observe_verified(
            &mut self,
            info: ObservedProc,
            proof: VerifiedDiscovery,
        ) -> bool {
            let direct_child = proof == VerifiedDiscovery::DirectChildOfSelf;
            if !self.boundary.is_pid_allowed(info.pid)
                || info.start < self.boundary.run_start
                || (direct_child && info.ppid != self.boundary.self_pid)
            {
                return false;
            }
            match self.tracked.get_mut(&info.pid) {
                Some(existing) if existing.start == info.start => {
                    existing.pgid = info.pgid;
                    existing.direct_child |= direct_child;
                    if !info.zombie && self.boundary.is_pgid_allowed(info.pgid) {
                        self.pgids.insert(info.pgid);
                    }
                    false
                }
                _ => {
                    self.tracked.insert(
                        info.pid,
                        TrackedEntry {
                            start: info.start,
                            pgid: info.pgid,
                            direct_child,
                        },
                    );
                    if !info.zombie && self.boundary.is_pgid_allowed(info.pgid) {
                        self.pgids.insert(info.pgid);
                    }
                    true
                }
            }
        }

        /// Re-checks every currently tracked PID against `query_proc`:
        /// - If the process is gone (`None`), has a different `start` time (PID reuse), has
        ///   `start < run_start`, or was tracked as a direct child whose `ppid` is no longer
        ///   `self_pid`, drops it from `self.tracked` and records it in `dropped_pids`.
        /// - Updates `pgid` for verified entries and prunes `self.pgids` to ONLY those PGIDs that
        ///   currently have at least one verified live (`!zombie`) tracked member.
        pub(crate) fn prune_and_verify_tracked(
            &mut self,
            query_proc: &impl Fn(i32) -> Option<ObservedProc>,
        ) -> VerifiedTrackedSnapshot {
            let mut live_pids = Vec::new();
            let mut live_pgids = BTreeSet::new();
            let mut dropped_pids = BTreeSet::new();
            let mut to_remove = Vec::new();

            for (&pid, entry) in &mut self.tracked {
                match query_proc(pid) {
                    Some(info)
                        if info.start == entry.start
                            && info.start >= self.boundary.run_start
                            && (!entry.direct_child || info.ppid == self.boundary.self_pid) =>
                    {
                        entry.pgid = info.pgid;
                        if !info.zombie {
                            live_pids.push(pid);
                            if self.boundary.is_pgid_allowed(info.pgid) {
                                live_pgids.insert(info.pgid);
                            }
                        }
                    }
                    _ => {
                        to_remove.push(pid);
                        dropped_pids.insert(pid);
                    }
                }
            }
            for pid in to_remove {
                self.tracked.remove(&pid);
            }
            self.pgids = live_pgids.clone();
            VerifiedTrackedSnapshot {
                live_pids,
                live_pgids,
                dropped_pids,
            }
        }

        pub(crate) fn contains_pid(&self, pid: i32) -> bool {
            self.tracked.contains_key(&pid)
        }

        /// Drops a PID immediately after reaping it so a rapid OS PID reuse (even within the same
        /// Linux clock tick) can never inherit the reaped process's tracked entry.
        pub(crate) fn forget_reaped_pid(&mut self, pid: i32) -> bool {
            self.tracked.remove(&pid).is_some()
        }

        pub(crate) fn matches_tracked(&self, info: ObservedProc) -> bool {
            self.tracked.get(&info.pid).is_some_and(|entry| {
                entry.start == info.start
                    && (!entry.direct_child || info.ppid == self.boundary.self_pid)
            })
        }

        pub(crate) fn tracked_pids(&self) -> Vec<i32> {
            self.tracked.keys().copied().collect()
        }

        #[cfg_attr(not(test), allow(dead_code))]
        pub(crate) fn tracked_pgids(&self) -> Vec<i32> {
            self.pgids.iter().copied().collect()
        }

        /// Re-verifies every tracked PID and PGID against live process state and produces the
        /// deduplicated, ordered list of [`SafeKillTarget`]s (PGIDs first, then individual PIDs).
        ///
        /// Guards against PID reuse (`live.start != entry.start` or `live.start < run_start`) and
        /// PGID reuse (only retains/inspects PGIDs with at least one verified live tracked member,
        /// and never signals `-pgid` if any member is protected, reused, or older than `run_start`).
        pub(crate) fn plan_targets(
            &mut self,
            query_proc: impl Fn(i32) -> Option<ObservedProc>,
            query_pgrp_members: impl Fn(i32) -> Option<Vec<ObservedProc>>,
        ) -> Vec<SafeKillTarget> {
            let mut targets = BTreeSet::new();
            let mut live_pgids_from_pids = BTreeSet::new();
            let mut dead_or_reused = Vec::new();
            let mut reused_pids = BTreeSet::new();

            for (&pid, entry) in &mut self.tracked {
                let Some(live) = query_proc(pid) else {
                    dead_or_reused.push(pid);
                    continue;
                };
                if live.start != entry.start
                    || live.start < self.boundary.run_start
                    || (entry.direct_child && live.ppid != self.boundary.self_pid)
                {
                    dead_or_reused.push(pid);
                    reused_pids.insert(pid);
                    continue;
                }
                entry.pgid = live.pgid;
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
            // Drop any PGID with no currently verified live tracked member so a reused PGID is
            // never inspected, adopted, or targeted.
            self.pgids = live_pgids_from_pids;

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
                            drop_pgids.push(pgid);
                            continue;
                        }
                        let has_verified_live_member = members
                            .iter()
                            .any(|m| !m.zombie && m.pgid == pgid && self.matches_tracked(*m));
                        if !has_verified_live_member {
                            drop_pgids.push(pgid);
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
                        targets.insert(pgid_target);
                    }
                }
            }
            for pgid in drop_pgids {
                self.pgids.remove(&pgid);
            }
            for member in discovered_members {
                let _ = self.observe_verified(member, VerifiedDiscovery::MemberOfVerifiedLivePgid);
            }

            targets.into_iter().collect()
        }
    }
}

use kill_guard::VerifiedDiscovery;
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
pub(crate) fn query_proc_macos_with_uid(pid: i32) -> Option<(ObservedProc, libc::uid_t)> {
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
pub(crate) fn macos_list_all_pids() -> Option<Vec<i32>> {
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

fn seed_verified_roots(
    roots: &[i32],
    state: &mut DescendantState,
    dropped_pids: &BTreeSet<i32>,
    query_proc: &impl Fn(i32) -> Option<ObservedProc>,
    queue: &mut Vec<i32>,
    mut pgid_queue: Option<&mut Vec<i32>>,
    newly_found: &mut Vec<i32>,
) {
    let boundary = state.boundary();
    for &root in roots {
        if root <= 0 {
            continue;
        }
        if root == boundary.self_pid {
            queue.push(root);
            continue;
        }
        if root == 1 || dropped_pids.contains(&root) || state.contains_pid(root) {
            continue;
        }
        let Some(info) = query_proc(root) else {
            continue;
        };
        if info.pid != root
            || info.ppid != boundary.self_pid
            || info.zombie
            || !boundary.is_pid_allowed(root)
            || info.start < boundary.run_start
        {
            continue;
        }
        if state.observe_verified(info, VerifiedDiscovery::DirectChildOfSelf) {
            newly_found.push(root);
        }
        if let Some(pgids) = pgid_queue.as_deref_mut()
            && boundary.is_pgid_allowed(info.pgid)
        {
            pgids.push(info.pgid);
        }
        queue.push(root);
    }
}

fn expand_verified_children(
    pid: i32,
    children: Vec<i32>,
    state: &mut DescendantState,
    query_proc: &impl Fn(i32) -> Option<ObservedProc>,
    queue: &mut Vec<i32>,
    mut pgid_queue: Option<&mut Vec<i32>>,
    newly_found: &mut Vec<i32>,
) {
    let boundary = state.boundary();
    for child in children {
        if !boundary.is_pid_allowed(child) {
            continue;
        }
        let Some(info) = query_proc(child) else {
            continue;
        };
        if info.pid != child || info.ppid != pid || info.start < boundary.run_start {
            continue;
        }
        if state.observe_verified(info, VerifiedDiscovery::ChildOfVerifiedParent) {
            newly_found.push(child);
        }
        if !info.zombie {
            if let Some(pgids) = pgid_queue.as_deref_mut()
                && boundary.is_pgid_allowed(info.pgid)
            {
                pgids.push(info.pgid);
            }
            queue.push(child);
        }
    }
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn expand_verified_pgid(
    pgid: i32,
    members: Vec<i32>,
    state: &mut DescendantState,
    query_proc: &impl Fn(i32) -> Option<ObservedProc>,
    queue: &mut Vec<i32>,
    newly_found: &mut Vec<i32>,
) {
    let boundary = state.boundary();
    let mut queried = Vec::with_capacity(members.len());
    let mut has_verified_live_member = false;
    for member_pid in members {
        if !boundary.is_pid_allowed(member_pid) {
            continue;
        }
        let Some(info) = query_proc(member_pid) else {
            continue;
        };
        if info.pid != member_pid || info.pgid != pgid || info.start < boundary.run_start {
            continue;
        }
        if !info.zombie && state.matches_tracked(info) {
            has_verified_live_member = true;
        }
        queried.push(info);
    }
    if !has_verified_live_member {
        return;
    }
    for info in queried {
        if state.observe_verified(info, VerifiedDiscovery::MemberOfVerifiedLivePgid) {
            newly_found.push(info.pid);
        }
        if !info.zombie {
            queue.push(info.pid);
        }
    }
}

/// Pure, mock-testable descendant tree walk shared between macOS production walks and unit tests.
///
/// 1. Re-verifies every previously tracked PID against its recorded `start` time: any exited or
///    reused PID is dropped immediately without calling `observe` or walking its children.
/// 2. Prunes tracked PGIDs to ONLY those backed by at least one currently verified live tracked
///    member so a reused PGID is never inspected, adopted, or targeted.
/// 3. Walks children of verified live processes (`info.ppid == parent_pid`) and members of verified
///    live PGIDs (`info.pgid == pgid`), recording newly discovered descendants via
///    [`DescendantState::observe_verified`].
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn walk_descendants_with(
    roots: &[i32],
    state: &mut DescendantState,
    query_proc: impl Fn(i32) -> Option<ObservedProc>,
    list_children: impl Fn(i32) -> Option<Vec<i32>>,
    list_pgrp_pids: impl Fn(i32) -> Option<Vec<i32>>,
) -> Vec<i32> {
    let boundary = state.boundary();
    let snapshot = state.prune_and_verify_tracked(&query_proc);
    let mut queue: Vec<i32> = snapshot.live_pids;
    let mut pgid_queue: Vec<i32> = snapshot.live_pgids.into_iter().collect();
    let mut newly_found = Vec::new();
    seed_verified_roots(
        roots,
        state,
        &snapshot.dropped_pids,
        &query_proc,
        &mut queue,
        Some(&mut pgid_queue),
        &mut newly_found,
    );

    let mut visited_pids = BTreeSet::new();
    let mut visited_pgids = BTreeSet::new();
    loop {
        if let Some(pid) = queue.pop() {
            if visited_pids.insert(pid)
                && let Some(children) = list_children(pid)
            {
                expand_verified_children(
                    pid,
                    children,
                    state,
                    &query_proc,
                    &mut queue,
                    Some(&mut pgid_queue),
                    &mut newly_found,
                );
            }
        } else if let Some(pgid) = pgid_queue.pop() {
            if visited_pgids.insert(pgid)
                && boundary.is_pgid_allowed(pgid)
                && let Some(members) = list_pgrp_pids(pgid)
            {
                expand_verified_pgid(
                    pgid,
                    members,
                    state,
                    &query_proc,
                    &mut queue,
                    &mut newly_found,
                );
            }
        } else {
            break;
        }
    }

    newly_found
}

/// Walks the macOS descendant tree from `roots`, all verified live tracked PIDs, and all verified
/// live tracked PGIDs, dropping dead/reused entries first and returning newly discovered PIDs.
#[cfg(target_os = "macos")]
pub(crate) fn macos_walk_descendants(roots: &[i32], state: &mut DescendantState) -> Vec<i32> {
    walk_descendants_with(
        roots,
        state,
        query_proc_macos,
        macos_list_child_pids,
        macos_list_pgrp_pids,
    )
}

/// Returns `true` ONLY when `ppid > 1` and `kill(ppid, 0)` failed specifically with `EPERM`,
/// proving the Seatbelt `(allow signal (target same-sandbox))` boundary blocks signaling our
/// outside parent while permitting signal-0 probes to same-sandbox peers.
///
/// NEVER returns `true` for `0` (signalable parent outside a fence) or `ESRCH` (parent exited).
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn is_signal_zero_eperm_isolated(ppid: i32, kill_rc: libc::c_int, errno: Option<i32>) -> bool {
    ppid > 1 && kill_rc == -1 && errno == Some(libc::EPERM)
}

#[cfg(target_os = "macos")]
fn macos_probe_same_sandbox_isolated() -> bool {
    #[allow(unsafe_code)]
    // SAFETY: `getppid` takes no pointers; `kill(ppid, 0)` probes signal permission without
    // delivering a signal.
    let (ppid, rc, err) = unsafe {
        let ppid = libc::getppid();
        if ppid <= 1 {
            return false;
        }
        let rc = libc::kill(ppid as libc::pid_t, 0);
        let err = (rc == -1)
            .then(|| std::io::Error::last_os_error().raw_os_error())
            .flatten();
        (ppid, rc, err)
    };
    is_signal_zero_eperm_isolated(ppid, rc, err)
}

/// Scans for live peers inside a confirmed `EPERM`-isolated Seatbelt sandbox.
///
/// Requires `same_sandbox_isolated == true`, boundary allowance, `can_signal_zero(pid) == true`
/// (strictly `kill(pid, 0) == 0`, NEVER `EPERM` or `ESRCH`), `uid == my_euid`, `!info.zombie`, and
/// `info.start >= run_start`.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn scan_same_sandbox_with(
    state: &mut DescendantState,
    same_sandbox_isolated: bool,
    my_euid: u32,
    list_all_pids: impl Fn() -> Option<Vec<i32>>,
    query_proc_with_uid: impl Fn(i32) -> Option<(ObservedProc, u32)>,
    can_signal_zero: impl Fn(i32) -> bool,
) -> Vec<i32> {
    if !same_sandbox_isolated {
        return Vec::new();
    }
    let Some(all) = list_all_pids() else {
        return Vec::new();
    };
    let mut newly_found = Vec::new();
    for pid in all {
        if !state.boundary().is_pid_allowed(pid) {
            continue;
        }
        if !can_signal_zero(pid) {
            continue;
        }
        if let Some((info, uid)) = query_proc_with_uid(pid) {
            if uid == my_euid
                && !info.zombie
                && info.start >= state.boundary().run_start
                && can_signal_zero(pid)
                && state.observe_verified(info, VerifiedDiscovery::SameSandboxPeer)
            {
                newly_found.push(pid);
            }
        }
    }
    newly_found
}

/// Scans for live processes whose macOS responsible PID equals a verified disclaimed
/// `responsible_root`, adding them to `state` (never replacing today's public tracker).
///
/// Requires `responsible_root == Some(root)` (`root > 1`), boundary allowance, `uid == my_euid`,
/// `!info.zombie`, `info.start >= run_start`, `get_responsible_pid(pid) == Some(root)`, and a
/// post-query start-time re-check against PID reuse.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn scan_responsible_with(
    responsible_root: Option<i32>,
    state: &mut DescendantState,
    my_euid: u32,
    list_all_pids: impl Fn() -> Option<Vec<i32>>,
    query_proc_with_uid: impl Fn(i32) -> Option<(ObservedProc, u32)>,
    get_responsible_pid: impl Fn(i32) -> Option<i32>,
) -> Vec<i32> {
    let Some(root_pid) = responsible_root.filter(|&p| p > 1) else {
        return Vec::new();
    };
    let Some(all) = list_all_pids() else {
        return Vec::new();
    };
    let mut newly_found = Vec::new();
    for pid in all {
        if pid == root_pid || !state.boundary().is_pid_allowed(pid) || state.contains_pid(pid) {
            continue;
        }
        let Some((info, uid)) = query_proc_with_uid(pid) else {
            continue;
        };
        if uid != my_euid || info.zombie || info.start < state.boundary().run_start {
            continue;
        }
        if get_responsible_pid(pid) != Some(root_pid) {
            continue;
        }
        // Re-verify process start time after responsibility lookup to defeat PID-reuse races.
        let Some((recheck, recheck_uid)) = query_proc_with_uid(pid) else {
            continue;
        };
        if recheck_uid == my_euid
            && !recheck.zombie
            && recheck.start == info.start
            && state.observe_verified(recheck, VerifiedDiscovery::ResponsibleProcess)
        {
            newly_found.push(pid);
        }
    }
    newly_found
}

#[cfg(target_os = "macos")]
fn macos_can_signal_zero(pid: i32) -> bool {
    if pid <= 1 {
        return false;
    }
    #[allow(unsafe_code)]
    // SAFETY: `kill(pid, 0)` probes signal permission without delivering a signal; only `== 0`
    // is accepted (NEVER `EPERM` or `ESRCH`).
    unsafe {
        libc::kill(pid as libc::pid_t, 0) == 0
    }
}

#[cfg(target_os = "macos")]
fn macos_scan_same_sandbox(state: &mut DescendantState, my_euid: libc::uid_t) -> Vec<i32> {
    scan_same_sandbox_with(
        state,
        true,
        my_euid,
        macos_list_all_pids,
        query_proc_macos_with_uid,
        macos_can_signal_zero,
    )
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
                && state.observe_verified(info, VerifiedDiscovery::RunToken)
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
pub(crate) fn query_proc_linux(pid: i32) -> Option<ObservedProc> {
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
fn expand_linux_snapshot(snapshot: &[ObservedProc], state: &mut DescendantState) {
    let boundary = state.boundary();
    let mut family: BTreeSet<i32> = state.tracked_pids().into_iter().collect();
    if boundary.self_pid > 0 {
        family.insert(boundary.self_pid);
    }
    let mut pgids: BTreeSet<i32> = snapshot
        .iter()
        .filter(|p| !p.zombie && boundary.is_pgid_allowed(p.pgid) && state.matches_tracked(**p))
        .map(|p| p.pgid)
        .collect();
    loop {
        let mut progressed = false;
        for &proc_info in snapshot {
            if proc_info.zombie || family.contains(&proc_info.pid) {
                continue;
            }
            let by_parent = family.contains(&proc_info.ppid);
            let by_pgid = pgids.contains(&proc_info.pgid);
            if !(by_parent || by_pgid)
                || proc_info.start < boundary.run_start
                || !boundary.is_pid_allowed(proc_info.pid)
            {
                continue;
            }
            let proof = if by_parent {
                VerifiedDiscovery::ChildOfVerifiedParent
            } else {
                VerifiedDiscovery::MemberOfVerifiedLivePgid
            };
            let _ = state.observe_verified(proc_info, proof);
            family.insert(proc_info.pid);
            if boundary.is_pgid_allowed(proc_info.pgid) {
                pgids.insert(proc_info.pgid);
            }
            progressed = true;
        }
        if !progressed {
            break;
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn linux_walk_descendants(roots: &[i32], state: &mut DescendantState) -> Option<Vec<ObservedProc>> {
    let verified = state.prune_and_verify_tracked(&query_proc_linux);
    let mut queue: Vec<i32> = verified.live_pids;
    let mut newly_found = Vec::new();
    seed_verified_roots(
        roots,
        state,
        &verified.dropped_pids,
        &query_proc_linux,
        &mut queue,
        None,
        &mut newly_found,
    );
    let mut visited = BTreeSet::new();
    while let Some(pid) = queue.pop() {
        if visited.insert(pid) {
            let children = linux_direct_children(pid);
            expand_verified_children(
                pid,
                children,
                state,
                &query_proc_linux,
                &mut queue,
                None,
                &mut newly_found,
            );
        }
    }
    let snapshot = linux_scan_proc_all()?;
    expand_linux_snapshot(&snapshot, state);
    Some(snapshot)
}

#[cfg(not(target_os = "macos"))]
fn linux_reap_any_children(watch: &GuestWatch) {
    watch.reap_children_with(|| {
        #[allow(unsafe_code)]
        // SAFETY: `waitpid(-1, NULL, WNOHANG)` is a non-blocking reap of exited subreaper children.
        unsafe {
            libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG)
        }
    });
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
    // SAFETY: pipe succeeded; the read end is new and not owned elsewhere.
    let rd = unsafe { OwnedFd::from_raw_fd(fds[0]) };
    #[allow(unsafe_code)]
    // SAFETY: the write end is a distinct new descriptor, also taken only once.
    let wr = unsafe { OwnedFd::from_raw_fd(fds[1]) };
    for fd in [rd.as_raw_fd(), wr.as_raw_fd()] {
        #[allow(unsafe_code)]
        // SAFETY: `fd` is a valid open pipe descriptor owned above.
        unsafe {
            let _ = libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
    }
    Ok((rd, wr))
}

fn empty_signal_action() -> libc::sigaction {
    #[allow(unsafe_code)]
    // SAFETY: sigaction is a C record whose integer and pointer fields admit zero.
    let mut sa: libc::sigaction = unsafe { std::mem::zeroed() };
    #[allow(unsafe_code)]
    // SAFETY: sa_mask is a writable sigset_t in the new record.
    unsafe { libc::sigemptyset(&mut sa.sa_mask) };
    sa
}

fn make_signal_pipe() -> std::io::Result<(OwnedFd, OwnedFd)> {
    let (rd, wr) = make_host_death_pipe()?;
    #[allow(unsafe_code)]
    // SAFETY: F_GETFL takes no third argument and wr is open.
    let flags = unsafe { libc::fcntl(wr.as_raw_fd(), libc::F_GETFL) };
    if flags >= 0 {
        #[allow(unsafe_code)]
        // SAFETY: F_SETFL takes integer flags and wr is still open.
        let _ = unsafe { libc::fcntl(wr.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) };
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
    let active = target.lock().unwrap_or_else(PoisonError::into_inner).take();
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
                let deadline = Instant::now() + Duration::from_millis(400);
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
                let n =
                    unsafe { libc::read(sig_rd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
                if n > 0 {
                    if CAUGHT_SIGNAL.load(Ordering::SeqCst) != 0 {
                        revoke_bound_target(&target);
                    }
                } else if n == 0 {
                    return;
                } else if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted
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
                let r =
                    unsafe { libc::read(sig_rd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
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
            let mut sa = empty_signal_action();
            sa.sa_sigaction = handle_termination_signal as *const () as libc::sighandler_t;
            sa.sa_flags = libc::SA_RESTART;
            #[allow(unsafe_code)]
            // SAFETY: sigaction is a C record whose integer and pointer fields admit zero.
            let mut old: libc::sigaction = unsafe { std::mem::zeroed() };
            #[allow(unsafe_code)]
            // SAFETY: both records live through the call; the handler is async-signal-safe.
            if unsafe { libc::sigaction(sig, &sa, &mut old) } == 0 {
                previous.push((sig, old));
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
pub fn fenced_shell_carrying(
    run: &Path,
    line: &str,
    pairs: &[&str],
    keep: usize,
    admit: &Admitted,
    carry: &Carriage,
) -> Result<ShellReceipt, Refusal> {
    fenced_shell_carrying_with_disclaim(run, line, pairs, keep, admit, carry, false)
}

/// [`fenced_shell_carrying`] with explicit opt-in for `sandbox.unproven_fence.disclaim_responsibility`
/// (default `false` in [`fenced_shell`] and [`fenced_shell_carrying`]).
pub fn fenced_shell_carrying_with_disclaim(
    run: &Path,
    line: &str,
    pairs: &[&str],
    keep: usize,
    admit: &Admitted,
    carry: &Carriage,
    disclaim_responsibility: bool,
) -> Result<ShellReceipt, Refusal> {
    match fenced_shell_carrying_inner(
        run,
        line,
        pairs,
        keep,
        admit,
        carry,
        disclaim_responsibility,
        None,
        false,
        None,
        None,
    ) {
        Ok(receipt) => Ok(receipt),
        Err(ShellRunError::Refused(refusal)) => Err(refusal),
        Err(ShellRunError::Stopped(_)) => unreachable!("no signal guard was installed"),
    }
}

/// The guest waits at its gate until step. Account the whole group before
/// opening it, and let the supervisor revoke and reap it on a proved wedge.
fn admitted_step(
    mut lease: crate::child::ChildLease,
    supervisor: &Supervisor,
    grant: Id,
    run: &Path,
    job: Compile,
    message: &[u8],
) -> Result<Vec<u8>, Refusal> {
    let group = lease.process_id();
    let (_, mut slot) = LocalSlot::start(run, job, Policy::default(), || Ok(((), group)))?;
    let (answer, recovery) = slot.watch(
        group,
        run,
        &[],
        || {
            supervisor.revoke(&grant);
        },
        || lease.step(message),
    );
    // Reap also closes an unopened gate. On failure ChildLease's Drop kills
    // and reaps the contained unit before returning the slot.
    let _ = lease.reap();
    slot.reaped()?;
    let Some(report) = recovery else {
        return answer;
    };
    if report.terminated {
        return Err(Refusal::new(
            WEDGED,
            format!("{}; cancelled unit {}", report.message, slot.slot.job.order),
        ));
    }
    let bytes = answer?;
    let Ok(mut receipt) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Ok(bytes);
    };
    if let Some(errors) = receipt["err"].as_array_mut() {
        errors.push(json!(format!("{WEDGED}: {}", report.message)));
    }
    Ok(receipt.to_string().into_bytes())
}

pub(crate) fn shell_env(job: &Compile, pairs: &[&str]) -> Vec<String> {
    let widths = job.widths(pairs.iter().filter_map(|s| s.split_once('=')));
    let mut env: Vec<_> = pairs
        .iter()
        .filter(|s| {
            !s.split_once('=')
                .is_some_and(|(key, _)| widths.iter().any(|(name, _)| *name == key))
        })
        .map(|s| s.to_string())
        .collect();
    env.extend(widths.map(|(key, value)| format!("{key}={value}")));
    env
}

#[allow(clippy::too_many_arguments)]
fn fenced_shell_carrying_inner(
    run: &Path,
    line: &str,
    pairs: &[&str],
    keep: usize,
    admit: &Admitted,
    carry: &Carriage,
    disclaim_responsibility: bool,
    signals: Option<&CliSignalGuard>,
    live: bool,
    memory_bytes: Option<NonZeroU64>,
    guest_run: Option<&Path>,
) -> Result<ShellReceipt, ShellRunError> {
    if let Some(reason) = signals.and_then(CliSignalGuard::stopped) {
        return Err(ShellRunError::Stopped(reason));
    }
    let runner = match std::env::current_exe().and_then(|exe| Ok((std::fs::read(&exe)?, exe))) {
        Ok((bytes, program)) => PinnedBuild {
            hash: ContentHash::of(&bytes),
            program,
            args: vec![
                "sandbox-guest".into(),
                guest_run.unwrap_or(run).display().to_string(),
                "--sh".into(),
            ],
        },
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
    for tool in carry
        .tools
        .iter()
        .filter_map(|t| std::fs::canonicalize(t).ok())
    {
        if tool.is_dir() {
            reads.push(tool.clone());
        } else if tool.is_file() {
            files.push(tool.clone());
        } else {
            continue;
        }
        named.push(format!("tool:{}", tool.display()));
    }
    if let (None, Some(scratch)) = (
        &tmp,
        carry
            .scratch
            .as_ref()
            .and_then(|s| std::fs::canonicalize(s).ok())
            .filter(|s| s.is_dir()),
    ) {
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
    let fence = if live { fence.map(Fence::heard) } else { fence };
    let supervisor = Arc::new(Supervisor::new(
        vec![runner.clone()],
        fence.into_iter().collect(),
    ));
    let grant = Id::of(
        Purpose::new("host.sandbox_run"),
        &[run.as_os_str().as_encoded_bytes()],
    );
    if let Some(reason) = signals.and_then(CliSignalGuard::stopped) {
        return Err(ShellRunError::Stopped(reason));
    }
    let spec = ChildSpec {
        policy: ChildPolicy::guest(disclaim_responsibility),
        build: runner.hash,
        fence: fence_name.clone(),
        grant,
        budget: with_memory_cap(budget, memory_bytes),
    };
    let lease = match supervisor.start(&spec) {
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
        return Err(ShellRunError::Stopped(reason));
    }
    let fence_record = lease.fence_record().clone();
    let job = Compile::local(
        StartKind::Shell,
        line,
        pairs.iter().filter_map(|pair| pair.split_once('=')),
    )
    .map_err(ShellRunError::Refused)?;
    let env = shell_env(&job, pairs);
    let keep = keep.to_string();
    let disclaimed = fence_record.tracking() == Some(UnfencedTracking::PublicAndResponsible);
    let message = disclaimed
        .then_some(DISCLAIMED_REQUEST_PREFIX)
        .into_iter()
        .chain(live.then_some(LIVE_REQUEST_PREFIX))
        .chain([keep.as_str(), line])
        .chain(env.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join("\0");
    let answer = match admitted_step(lease, &supervisor, grant, run, job, message.as_bytes()) {
        Ok(answer) => answer,
        Err(refusal) => {
            if let Some(reason) = signals.and_then(CliSignalGuard::stopped) {
                return Err(ShellRunError::Stopped(reason));
            }
            return Err(ShellRunError::Refused(refusal));
        }
    };
    if let Some(reason) = signals.and_then(CliSignalGuard::stopped) {
        return Err(ShellRunError::Stopped(reason));
    }
    let receipt: serde_json::Value = serde_json::from_slice(&answer)
        .unwrap_or_else(|_| json!({"exit": null, "last": String::from_utf8_lossy(&answer)}));
    let lines = |key: &str| {
        receipt[key]
            .as_array()
            .map(|all| {
                all.iter()
                    .filter_map(|l| l.as_str().map(str::to_string))
                    .collect()
            })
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

/// Serializes a `sandbox-run --sh` receipt to JSON.
///
/// Proved fences emit the exact keys of today with no tracking field (byte-for-byte unchanged);
/// unproven fences include `fence_badge`, `fence_reason`, and `tracking`.
pub(crate) fn shell_receipt_json(receipt: &ShellReceipt, command: &str) -> serde_json::Value {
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
        "command": command,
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
    if let Some(tracking) = receipt.fence_record.tracking() {
        out["tracking"] = json!(tracking.as_str());
    }
    out
}

/// Serializes a `sandbox-run <run> <program>` receipt to JSON.
///
/// Proved fences emit the exact keys of today with no tracking field (byte-for-byte unchanged);
/// unproven fences include `fence_badge`, `fence_reason`, and `tracking`.
pub(crate) fn program_receipt_json(
    fence: &Name,
    fence_record: &FenceRecord,
    command: &str,
    receipt: &serde_json::Value,
) -> serde_json::Value {
    let mut out = json!({
        "fence": fence.as_str(),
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
    if let Some(tracking) = fence_record.tracking() {
        out["tracking"] = json!(tracking.as_str());
    }
    out
}

fn shell_main(shell: &Shell, signals: &CliSignalGuard) -> ExitCode {
    let Ok(run) = std::fs::canonicalize(shell.run) else {
        eprintln!(
            "the run's folder {} is no folder of this machine",
            shell.run
        );
        return ExitCode::from(2);
    };
    match fenced_shell_carrying_inner(
        &run,
        shell.line,
        shell.pairs,
        shell.keep,
        &shell.admit,
        &shell.carry,
        shell.disclaim_responsibility,
        Some(signals),
        shell.live,
        shell.memory_bytes,
        None,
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
            let out = shell_receipt_json(&receipt, shell.line);
            println!("{out}");
            ExitCode::SUCCESS
        }
    }
}

/// `sandbox-run`: runs one program of the run's folder behind the fence and prints its receipt.
pub fn main(rest: &[&str]) -> ExitCode {
    let mut initial_host_fd: Option<libc::c_int> = None;
    let mut initial_disclaim = false;
    let mut rest = rest;
    loop {
        match rest {
            ["--host-fd", fd, more @ ..] if initial_host_fd.is_none() => {
                let Some(parsed) = parse_host_fd_arg(fd) else {
                    eprintln!("invalid --host-fd value: {fd}");
                    return ExitCode::from(2);
                };
                initial_host_fd = Some(parsed);
                rest = more;
            }
            ["--disclaim-responsibility", more @ ..] if !initial_disclaim => {
                initial_disclaim = true;
                rest = more;
            }
            _ => break,
        }
    }
    if let ["--sh", rest @ ..] = rest {
        let Some(shell) = shell_args_with_disclaim(rest, initial_host_fd, initial_disclaim) else {
            eprintln!(
                "usage: sandbox-run --sh [--plain] [--live] [--disclaim-responsibility] [--keep <n>] \
                 [--memory-bytes <n>] [--admit <set>] [--carry <words>] [--host-fd <fd>] <run folder> <command line> [<NAME=value>...]"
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
    let mut disclaim_responsibility = initial_disclaim;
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
            ["--disclaim-responsibility", more @ ..] if !disclaim_responsibility => {
                disclaim_responsibility = true;
                rest = more;
            }
            _ => break,
        }
    }
    let [run, command, args @ ..] = rest else {
        eprintln!(
            "usage: sandbox-run [--fence process] [--disclaim-responsibility] [--host-fd <fd>] \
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
    program_main(
        process,
        disclaim_responsibility,
        run,
        command,
        args,
        &signals,
    )
}

fn program_main(
    process: bool,
    disclaim_responsibility: bool,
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
        return refused(&Refusal::new(
            COMMAND_NOT_IN_RUN,
            format!("{command} is not a file of the run's folder, named plainly"),
        ));
    }
    let runner = match std::env::current_exe().and_then(|exe| Ok((std::fs::read(&exe)?, exe))) {
        Ok((bytes, program)) => PinnedBuild {
            hash: ContentHash::of(&bytes),
            program,
            args: vec!["sandbox-guest".into(), run.display().to_string()],
        },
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
    let supervisor = Arc::new(Supervisor::new(
        vec![runner.clone()],
        fence.into_iter().collect(),
    ));
    let grant = Id::of(
        Purpose::new("host.sandbox_run"),
        &[run.as_os_str().as_encoded_bytes()],
    );
    if let Some(reason) = signals.stopped() {
        return stop_exit_code(reason);
    }
    let spec = ChildSpec {
        policy: ChildPolicy::guest(disclaim_responsibility),
        build: runner.hash,
        fence: name.clone(),
        grant,
        budget: budget(),
    };
    let lease = match supervisor.start(&spec) {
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
        return stop_exit_code(reason);
    }
    let fence_record = lease.fence_record().clone();
    let disclaimed = fence_record.tracking() == Some(UnfencedTracking::PublicAndResponsible);
    let job = match Compile::local(StartKind::Test, &args.join(" "), std::iter::empty()) {
        Ok(job) => job,
        Err(reason) => return refused(&reason),
    };
    let message = disclaimed
        .then_some(DISCLAIMED_REQUEST_PREFIX)
        .into_iter()
        .chain(std::iter::once(command))
        .chain(args.iter().copied())
        .collect::<Vec<_>>()
        .join("\0");
    let answer = match admitted_step(lease, &supervisor, grant, &run, job, message.as_bytes()) {
        Ok(answer) => answer,
        Err(refusal) => {
            if let Some(reason) = signals.stopped() {
                return stop_exit_code(reason);
            }
            return refused(&refusal);
        }
    };
    if let Some(reason) = signals.stopped() {
        return stop_exit_code(reason);
    }
    let receipt: serde_json::Value = serde_json::from_slice(&answer)
        .unwrap_or_else(|_| json!({"exit": null, "last": String::from_utf8_lossy(&answer)}));
    let out = program_receipt_json(&name, &fence_record, command, &receipt);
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
    // SAFETY: a zeroed siginfo_t is a valid output buffer, with pid zero for no event.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    #[allow(unsafe_code)]
    // SAFETY: info is writable for this call; WNOWAIT probes without reaping.
    let ret = unsafe {
        libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &raw mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    if ret == 0 {
        #[cfg(target_os = "macos")]
        let si_pid = info.si_pid;
        #[cfg(not(target_os = "macos"))]
        #[allow(unsafe_code)]
        // SAFETY: waitid succeeded; the child status contains the PID, or zero for no event.
        let si_pid = unsafe { info.si_pid() };
        return si_pid != 0;
    }
    if std::io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD) {
        return true;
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
    /// `Some(self_pid)` ONLY when `sandbox-run` confirmed `responsibility_spawnattrs_setdisclaim`
    /// succeeded for this `sandbox-guest` AND `responsibility_get_pid_responsible_for_pid(self_pid)
    /// == self_pid` holds. Never set behind a proved Seatbelt fence or when Setting is OFF.
    #[cfg(target_os = "macos")]
    responsible_root: Option<i32>,
    /// Shared kqueue descriptor so `spawn_watched` can attach `EVFILT_PROC` on the direct child
    /// synchronously BEFORE releasing start-hold suspension (0 ms delay).
    #[cfg(target_os = "macos")]
    kq: Option<OwnedFd>,
    #[cfg(target_os = "macos")]
    attached_pids: Mutex<BTreeSet<i32>>,
}

impl GuestWatch {
    fn new(shell: bool, disclaimed: bool) -> (Self, Option<OwnedFd>) {
        let self_pid = std::process::id() as libc::pid_t;

        #[cfg(target_os = "macos")]
        let run_start = query_proc_macos(self_pid)
            .map(|info| info.start)
            .unwrap_or(ProcStartTime::ZERO);
        #[cfg(not(target_os = "macos"))]
        let run_start = query_proc_linux(self_pid)
            .map(|info| info.start)
            .unwrap_or(ProcStartTime::ZERO);

        #[cfg(target_os = "macos")]
        let (my_euid, same_sandbox_isolated, run_token, run_token_env, responsible_root) = {
            #[allow(unsafe_code)]
            // SAFETY: POSIX `geteuid` takes no pointers.
            let my_euid = unsafe { libc::geteuid() };
            let isolated = macos_probe_same_sandbox_isolated();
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
            let resp_root = if disclaimed && !isolated && self_pid > 1 {
                (crate::child::macos::query_responsible_pid(self_pid) == Some(self_pid))
                    .then_some(self_pid)
            } else {
                None
            };
            (my_euid, isolated, token, env_entry, resp_root)
        };
        #[cfg(not(target_os = "macos"))]
        let _ = (shell, disclaimed);

        let (usr2_rd, usr2_wr) = match make_signal_pipe() {
            Ok((rd, wr)) => {
                GUEST_USR2_PIPE_WR.store(wr.as_raw_fd(), Ordering::SeqCst);
                let mut sa = empty_signal_action();
                sa.sa_sigaction = handle_guest_immediate_kill as *const () as libc::sighandler_t;
                sa.sa_flags = libc::SA_RESTART;
                #[allow(unsafe_code)]
                // SAFETY: the handler uses async-signal-safe write; the old action is optional.
                let _ = unsafe { libc::sigaction(libc::SIGUSR2, &sa, std::ptr::null_mut()) };
                (Some(rd), Some(wr))
            }
            Err(_) => (None, None),
        };

        #[cfg(target_os = "macos")]
        let kq = {
            #[allow(unsafe_code)]
            // SAFETY: `kqueue(2)` takes no arguments.
            let kq_raw = unsafe { libc::kqueue() };
            if kq_raw >= 0 {
                #[allow(unsafe_code)]
                // SAFETY: `kq_raw` is a freshly opened kqueue descriptor.
                let owned = unsafe {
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
                // SAFETY: `changes` points to valid stack `kevent` entries for `owned`.
                let rc = unsafe {
                    libc::kevent(
                        owned.as_raw_fd(),
                        changes.as_ptr(),
                        changes.len() as libc::c_int,
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null(),
                    )
                };
                (rc >= 0).then_some(owned)
            } else {
                None
            }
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
                #[cfg(target_os = "macos")]
                responsible_root,
                #[cfg(target_os = "macos")]
                kq,
                #[cfg(target_os = "macos")]
                attached_pids: Mutex::new(BTreeSet::new()),
            },
            usr2_rd,
        )
    }

    #[cfg(test)]
    fn for_test(boundary: KillBoundary) -> Self {
        Self {
            child_pid: AtomicU32::new(0),
            state: AtomicU8::new(GUEST_RUNNING),
            descendants: Mutex::new(DescendantState::new(boundary)),
            _usr2_wr: None,
            #[cfg(target_os = "macos")]
            my_euid: 0,
            #[cfg(target_os = "macos")]
            same_sandbox_isolated: false,
            #[cfg(target_os = "macos")]
            run_token: None,
            #[cfg(target_os = "macos")]
            run_token_env: None,
            #[cfg(target_os = "macos")]
            responsible_root: None,
            #[cfg(target_os = "macos")]
            kq: None,
            #[cfg(target_os = "macos")]
            attached_pids: Mutex::new(BTreeSet::new()),
        }
    }

    #[cfg(target_os = "macos")]
    fn attach_kqueue_pid(&self, pid: i32) {
        let Some(ref kq) = self.kq else {
            return;
        };
        let mut attached = self
            .attached_pids
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        attach_kqueue_proc(kq.as_raw_fd(), pid, &mut attached);
    }

    #[cfg(target_os = "macos")]
    fn detach_kqueue_pid(&self, pid: i32) {
        self.attached_pids
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&pid);
    }

    #[cfg(target_os = "macos")]
    fn run_token(&self) -> Option<&str> {
        self.run_token.as_deref()
    }

    /// Captures the newly spawned direct child's live identity BEFORE `child.wait_with_output()`
    /// can reap it, then arms `child_pid` so watchdogs and teardown only signal it via verified
    /// identity.
    fn arm_child(&self, pid: u32) {
        if let Ok(pid_i32) = i32::try_from(pid)
            && pid_i32 > 1
        {
            #[cfg(target_os = "macos")]
            let observed = query_proc_macos(pid_i32);
            #[cfg(not(target_os = "macos"))]
            let observed = query_proc_linux(pid_i32);

            if let Some(info) = observed {
                let mut state = self
                    .descendants
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                let _ = state.observe_verified(info, VerifiedDiscovery::DirectChildOfSelf);
            }
        }
        self.child_pid.store(pid, Ordering::SeqCst);
    }

    /// Atomically clears `child_pid` when `pid` is reaped (whether by `child.wait_with_output()`
    /// or by Linux subreaper `waitpid(-1)`) and drops `pid` from tracked descendants immediately.
    fn note_reaped_pid(&self, pid: i32) {
        if let Ok(pid_u32) = u32::try_from(pid)
            && pid_u32 > 1
        {
            let _ = self
                .child_pid
                .compare_exchange(pid_u32, 0, Ordering::SeqCst, Ordering::SeqCst);
        }
        if pid > 1 {
            let mut state = self
                .descendants
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let _ = state.forget_reaped_pid(pid);
        }
    }

    #[cfg(any(not(target_os = "macos"), test))]
    fn reap_children_with(&self, mut wait_next: impl FnMut() -> libc::pid_t) {
        loop {
            let rc = wait_next();
            if rc <= 0 {
                break;
            }
            self.note_reaped_pid(rc as i32);
        }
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

    /// Light child-tree maintenance during normal execution on macOS.
    ///
    /// NEVER calls `macos_list_all_pids()`; full same-sandbox / run-token sweeps run only at
    /// teardown/stop in [`Self::scan_and_plan_targets`].
    #[cfg(target_os = "macos")]
    fn scan_descendants(&self) -> Vec<i32> {
        let roots = self.root_pids();
        let mut state = self
            .descendants
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        macos_walk_descendants(&roots, &mut state)
    }

    #[cfg(target_os = "macos")]
    fn tracked_pids(&self) -> Vec<i32> {
        self.descendants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .tracked_pids()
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
            } else {
                if let Some(ref env_entry) = self.run_token_env {
                    let extra =
                        macos_scan_run_token(&mut state, self.my_euid, env_entry.as_bytes());
                    if !extra.is_empty() {
                        let _ = macos_walk_descendants(&extra, &mut state);
                    }
                }
                if let Some(resp_root) = self.responsible_root {
                    let extra = crate::child::macos::scan_responsible(
                        Some(resp_root),
                        &mut state,
                        self.my_euid,
                    );
                    if !extra.is_empty() {
                        let _ = macos_walk_descendants(&extra, &mut state);
                    }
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
        let deadline = Instant::now() + TEARDOWN_SWEEP_DEADLINE;
        loop {
            #[cfg(not(target_os = "macos"))]
            linux_reap_any_children(self);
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
    let pid = std::process::id() as libc::pid_t;
    if pid > 1 {
        #[allow(unsafe_code)]
        // SAFETY: getpgrp takes no arguments.
        if unsafe { libc::getpgrp() } != pid {
            #[allow(unsafe_code)]
            // SAFETY: zeroes select this process and its own process group.
            let _ = unsafe { libc::setpgid(0, 0) };
        }
        #[cfg(target_os = "linux")]
        {
            #[allow(unsafe_code)]
            // SAFETY: PR_SET_CHILD_SUBREAPER takes a scalar boolean, not a pointer.
            let _ = unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) };
        }
    }
}

fn guest_group_target() -> Option<libc::pid_t> {
    let my_pid = std::process::id() as libc::pid_t;
    #[allow(unsafe_code)]
    // SAFETY: getpgrp takes no arguments.
    let pgid = unsafe { libc::getpgrp() };
    if pgid > 1 && pgid == my_pid {
        Some(-pgid)
    } else if my_pid == 1 {
        Some(if pgid > 1 { -pgid } else { 0 })
    } else {
        None
    }
}

const TEARDOWN_SWEEP_DEADLINE: Duration = Duration::from_millis(350);

/// Tears down EVERY tracked external descendant PGID and descendant PID first (including the
/// direct child strictly via verified process identity), then signals our own guest process group
/// (`PGID_2`) with `SIGKILL` and exits immediately. Never returns.
fn kill_guest_group_and_exit(watch: &GuestWatch) -> ! {
    let deadline = Instant::now() + TEARDOWN_SWEEP_DEADLINE;
    loop {
        let targets = watch.scan_and_plan_targets();
        if targets.is_empty() {
            #[cfg(not(target_os = "macos"))]
            linux_reap_any_children(watch);
            break;
        }
        for target in targets {
            send_safe_target(target, libc::SIGKILL);
        }
        #[cfg(not(target_os = "macos"))]
        linux_reap_any_children(watch);
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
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
    // Ignore SIGTERM so the group signal cannot stop the watchdog before escalation.
    let mut sa = empty_signal_action();
    sa.sa_sigaction = libc::SIG_IGN;
    #[allow(unsafe_code)]
    // SAFETY: sa holds the standard ignore disposition and no old action is requested.
    let _ = unsafe { libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut()) };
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
    let Some(ref kq) = watch.kq else {
        run_guest_watchdog_poll(watch, usr2_rd);
        return;
    };
    let mut initial_child_attached = false;
    #[allow(unsafe_code)]
    // SAFETY: `kevent` is a plain C struct safe to zero-initialize.
    let mut events: [libc::kevent; 16] = unsafe { std::mem::zeroed() };
    let mut buf = [0u8; 64];
    loop {
        if watch.state.load(Ordering::SeqCst) == GUEST_DONE {
            return;
        }
        let child = watch.child_pid.load(Ordering::SeqCst) as i32;
        if child > 1 && !initial_child_attached {
            watch.attach_kqueue_pid(child);
            let _ = watch.scan_descendants();
            for pid in watch.tracked_pids() {
                watch.attach_kqueue_pid(pid);
            }
            initial_child_attached = true;
        }
        let timeout = libc::timespec {
            tv_sec: 0,
            tv_nsec: if child <= 1 {
                10_000_000
            } else if watch.same_sandbox_isolated {
                500_000_000
            } else {
                250_000_000
            },
        };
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
            if filter == libc::EVFILT_READ
                && usr2_rd.as_ref().is_some_and(|u| u.as_raw_fd() == ident)
            {
                if watch.mark_immediate_kill() {
                    kill_guest_group_and_exit(watch);
                }
                return;
            } else if filter == libc::EVFILT_READ && ident == libc::STDIN_FILENO {
                #[allow(unsafe_code)]
                // SAFETY: `STDIN_FILENO` stays open for `sandbox-guest` and `buf` is valid memory.
                let r =
                    unsafe { libc::read(libc::STDIN_FILENO, buf.as_mut_ptr().cast(), buf.len()) };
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
                    watch.detach_kqueue_pid(ident);
                }
            }
        }
        let child_now = watch.child_pid.load(Ordering::SeqCst) as i32;
        if child_now > 1 && (saw_proc_event || !watch.same_sandbox_isolated) {
            for pid in watch.scan_descendants() {
                watch.attach_kqueue_pid(pid);
            }
        }
    }
    if watch.mark_parent_gone() {
        graceful_teardown_on_parent_gone(watch);
    }
}

fn run_guest_watchdog_poll(watch: &GuestWatch, usr2_rd: Option<OwnedFd>) {
    let mut buf = [0u8; 64];
    #[cfg(target_os = "macos")]
    let mut initial_scanned = false;
    loop {
        if watch.state.load(Ordering::SeqCst) == GUEST_DONE {
            return;
        }
        let child = watch.child_pid.load(Ordering::SeqCst);
        if child > 1 {
            #[cfg(target_os = "macos")]
            {
                if !watch.same_sandbox_isolated || !initial_scanned {
                    let _ = watch.scan_descendants();
                    initial_scanned = true;
                }
            }
            #[cfg(not(target_os = "macos"))]
            watch.scan_descendants();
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
        #[cfg(target_os = "macos")]
        let poll_ms: libc::c_int = if child <= 1 {
            10
        } else if watch.same_sandbox_isolated {
            500
        } else {
            250
        };
        #[cfg(not(target_os = "macos"))]
        let poll_ms: libc::c_int = 25;
        #[allow(unsafe_code)]
        // SAFETY: `pfds` holds `nfds` valid `pollfd` entries.
        let rc = unsafe { libc::poll(pfds.as_mut_ptr(), nfds, poll_ms) };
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
                let n =
                    unsafe { libc::read(libc::STDIN_FILENO, buf.as_mut_ptr().cast(), buf.len()) };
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

/// [`std::process::Child::wait_with_output`], and each piece of the two outputs copied to this guest's own error output
/// as it comes. A copy that fails costs the run nothing.
fn wait_copying(mut child: std::process::Child) -> std::io::Result<std::process::Output> {
    fn copied(from: Option<impl Read>) -> std::io::Result<Vec<u8>> {
        let (mut all, mut piece) = (Vec::new(), [0; 8192]);
        let Some(mut from) = from else { return Ok(all) };
        loop {
            match from.read(&mut piece) {
                Ok(0) => return Ok(all),
                Ok(n) => {
                    let _ = std::io::stderr().write_all(&piece[..n]);
                    all.extend_from_slice(&piece[..n]);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let (stdout, stderr) = std::thread::scope(|threads| {
        let err = threads.spawn(|| copied(err));
        (copied(out), err.join().expect("a copy does not panic"))
    });
    let status = child.wait()?;
    Ok(std::process::Output {
        status,
        stdout: stdout?,
        stderr: stderr?,
    })
}

fn spawn_watched(
    command: &mut std::process::Command,
    watch: &GuestWatch,
    live: bool,
) -> std::io::Result<std::process::Output> {
    if watch.stopping() {
        kill_guest_group_and_exit(watch);
    }
    let mut child = command.spawn()?;
    let pid = child.id();
    watch.arm_child(pid);
    #[cfg(target_os = "macos")]
    if let Ok(pid_i32) = i32::try_from(pid) {
        watch.attach_kqueue_pid(pid_i32);
    }
    let _ = watch.scan_descendants();
    if watch.stopping() {
        kill_guest_group_and_exit(watch);
    }
    drop(child.stdin.take());
    let output = if live {
        wait_copying(child)
    } else {
        child.wait_with_output()
    };
    if let Ok(pid_i32) = i32::try_from(pid) {
        watch.note_reaped_pid(pid_i32);
    } else {
        watch.child_pid.store(0, Ordering::SeqCst);
    }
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
/// with the folder as its working folder and no inherited environment, and answers the tag and the receipt.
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
    let (tag, message) = request.split_at(16);
    let all_words: Vec<String> = message
        .split(|b| *b == 0)
        .map(|w| String::from_utf8_lossy(w).into_owned())
        .collect();
    let (disclaimed, words) = match all_words.split_first() {
        Some((first, rest)) if first == DISCLAIMED_REQUEST_PREFIX => (true, rest),
        _ => (false, all_words.as_slice()),
    };
    let (live, words) = match words.split_first() {
        Some((first, rest)) if shell && first == LIVE_REQUEST_PREFIX => (true, rest),
        _ => (false, words),
    };
    ensure_own_process_group();
    let (watch, usr2_rd) = GuestWatch::new(shell, disclaimed);
    let watch = Arc::new(watch);
    start_guest_stdin_watchdog(Arc::clone(&watch), usr2_rd);
    let receipt = if shell {
        run_shell(Path::new(run), words, &watch, live)
    } else {
        run_one(Path::new(run), words, &watch)
    };
    if !watch.finish_cleanly() {
        kill_guest_group_and_exit(&watch);
    }
    let mut out = std::io::stdout().lock();
    let sent = out
        .write_all(&frames(
            &[tag, receipt.to_string().as_bytes()].concat(),
            FRAME_BYTES,
        ))
        .and_then(|()| out.flush());
    if sent.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// The shell mode's run: the words are how many lines to keep, the command line and its `NAME=value` pairs; the
/// system's `sh` runs the line in the run's folder with those pairs alone (and the system's `PATH` if none names one).
fn run_shell(run: &Path, words: &[String], watch: &GuestWatch, live: bool) -> serde_json::Value {
    let [keep, line, pairs @ ..] = words else {
        return json!({"exit": null, "last": "no command line was named", "out": [], "err": []});
    };
    let keep: usize = keep.parse().unwrap_or(20);
    let sh = std::fs::canonicalize("/bin/sh").unwrap_or_else(|_| PathBuf::from("/bin/sh"));
    let piped = std::process::Stdio::piped;
    let mut command = std::process::Command::new(&sh);
    command
        .arg("-c")
        .arg(line)
        .env_clear()
        .current_dir(run)
        .stdin(piped())
        .stdout(piped())
        .stderr(piped());
    if !pairs.iter().any(|p| p.starts_with("PATH=")) {
        command.env("PATH", "/usr/local/bin:/usr/bin:/bin");
    }
    #[cfg(target_os = "macos")]
    if let Some(token) = watch.run_token()
        && !pairs
            .iter()
            .any(|p| p.starts_with("ONEIRON_SANDBOX_RUN_TOKEN="))
    {
        command.env("ONEIRON_SANDBOX_RUN_TOKEN", token);
    }
    for pair in pairs {
        if let Some((name, value)) = pair.split_once('=') {
            command.env(name, value);
        }
    }
    let output = spawn_watched(&mut command, watch, live);
    let kept = |bytes: &[u8]| {
        let text = String::from_utf8_lossy(bytes);
        let lines: Vec<String> = text
            .lines()
            .map(|l| l.chars().take(LINE_CHARS).collect())
            .collect();
        lines[lines.len().saturating_sub(keep)..].to_vec()
    };
    match output {
        Ok(output) => {
            let last = |bytes: &[u8]| {
                String::from_utf8_lossy(bytes)
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .map(|l| l.chars().take(LINE_CHARS).collect::<String>())
            };
            let mut line = last(&output.stdout)
                .or_else(|| last(&output.stderr))
                .unwrap_or_default();
            let exit = output
                .status
                .code()
                .map_or_else(|| json!(format!("signal: {}", output.status)), |c| json!(c));
            let mut out = kept(&output.stdout);
            // a command that failed after the fence refused an access: its receipt names the first one, last
            if let Some(refused) =
                first_refused(&output.stderr).filter(|_| output.status.code() != Some(0))
            {
                line = format!("{FENCE_REFUSED}: {refused}");
                out.push(line.clone());
            }
            json!({"exit": exit, "last": line, "out": out, "err": kept(&output.stderr)})
        }
        Err(e) => {
            json!({"exit": null, "last": format!("sh was not started: {e}"), "out": [], "err": [format!("sh was not started: {e}")]})
        }
    }
}

/// The word of the line a failed command's receipt adds when an access was refused (row
/// fence-runs-toolchain-and-seat-scratch).
pub const FENCE_REFUSED: &str = "host.fence.refused";

/// What a refused access reads as in an error output: Landlock's refusal, the system-call filter's, and a write to a
/// folder that is only read.
const REFUSALS: [&str; 4] = [
    "Permission denied",
    "Operation not permitted",
    "Function not implemented",
    "Read-only file system",
];

/// The first line of an error output that tells of a refused access (the path and the access, as the program said
/// it); none when no line does.
pub(crate) fn first_refused(err: &[u8]) -> Option<String> {
    String::from_utf8_lossy(err)
        .lines()
        .find(|l| REFUSALS.iter().any(|r| l.contains(r)))
        .map(|l| l.chars().take(LINE_CHARS).collect())
}

fn run_one(run: &Path, words: &[String], watch: &GuestWatch) -> serde_json::Value {
    let Some((command, args)) = words.split_first().filter(|(c, _)| plain(c)) else {
        return json!({"exit": null, "last": format!("{COMMAND_NOT_IN_RUN}: no program of the run's folder was named")});
    };
    // Its input is a pipe closed at once: behind the fence there is no `/dev/null` to open.
    let piped = std::process::Stdio::piped;
    let mut cmd = std::process::Command::new(run.join(command));
    let tokens = Compile::test_width(args).to_string();
    cmd.args(args)
        .env_clear()
        .env("CARGO_BUILD_JOBS", &tokens)
        .env("RUST_TEST_THREADS", &tokens)
        .current_dir(run)
        .stdin(piped())
        .stdout(piped())
        .stderr(piped());
    let output = spawn_watched(&mut cmd, watch, false);
    match output {
        Ok(output) => {
            let last = |bytes: &[u8]| {
                String::from_utf8_lossy(bytes)
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .map(str::to_string)
            };
            let line = last(&output.stdout)
                .or_else(|| last(&output.stderr))
                .unwrap_or_default();
            let exit = output
                .status
                .code()
                .map_or_else(|| json!(format!("signal: {}", output.status)), |c| json!(c));
            json!({"exit": exit, "last": line})
        }
        Err(e) => json!({"exit": null, "last": format!("{command} was not started: {e}")}),
    }
}

/// Cached real host fence capability probe: checks `/dev/kvm`, microVM binaries, container
/// runtime availability, and runs the `pack_sandbox_runner::interpreter_pin` readiness check once.
static HOST_FENCE_PROBE: std::sync::OnceLock<pack_sandbox_runner::HostFenceProbe> =
    std::sync::OnceLock::new();

const MICROVM_BINARIES: [&str; 2] = ["firecracker", "cloud-hypervisor"];
const CONTAINER_BINARIES: [&str; 4] = ["podman", "docker", "runc", "crun"];

fn binary_is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn kvm_device_is_usable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        if !meta.file_type().is_char_device() {
            return false;
        }
    }
    let Ok(file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
    else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        file.metadata()
            .is_ok_and(|opened| opened.file_type().is_char_device())
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        true
    }
}

fn any_executable_in_dirs(names: &[&str], dirs: &[PathBuf]) -> bool {
    names
        .iter()
        .any(|name| dirs.iter().any(|dir| binary_is_executable(&dir.join(name))))
}

fn search_dirs_from_env() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|raw| std::env::split_paths(&raw).collect())
        .unwrap_or_default();
    for fallback in ["/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"] {
        let path = PathBuf::from(fallback);
        if !dirs.contains(&path) {
            dirs.push(path);
        }
    }
    dirs
}

/// Probes host fence capabilities using explicit device/binary search paths and interpreter.
pub fn probe_host_fences_with(
    kvm_device_path: &Path,
    binary_dirs: &[PathBuf],
    interpreter: &pack_sandbox_runner::InProgram,
) -> pack_sandbox_runner::HostFenceProbe {
    let kvm_device = kvm_device_is_usable(kvm_device_path);
    let microvm_installed = any_executable_in_dirs(&MICROVM_BINARIES, binary_dirs);
    let container = any_executable_in_dirs(&CONTAINER_BINARIES, binary_dirs);
    let fences_here = pack_sandbox_runner::fence_choice::FencesHere {
        kvm_device,
        microvm_installed,
        container,
    };
    let readiness =
        pack_sandbox_runner::interpreter_pin::probe_in_program_readiness(interpreter).ok();
    pack_sandbox_runner::HostFenceProbe::new(fences_here, readiness)
}

/// Probes real host fence capabilities fresh (uncached): `/dev/kvm`, microVM and container
/// runtime binaries, and the `interpreter_pin` readiness check.
pub fn probe_host_fences_fresh() -> pack_sandbox_runner::HostFenceProbe {
    let dirs = search_dirs_from_env();
    probe_host_fences_with(
        Path::new("/dev/kvm"),
        &dirs,
        &pack_sandbox_runner::InProgram::default(),
    )
}

/// Returns the host's real probed fence capabilities, running `interpreter_pin` readiness once.
pub fn probe_host_fences() -> pack_sandbox_runner::HostFenceProbe {
    *HOST_FENCE_PROBE.get_or_init(probe_host_fences_fresh)
}

/// Builds a [`pack_sandbox_runner::SandboxBody`] wired with this host's real probed fence
/// capabilities and `interpreter_pin` readiness result.
pub fn sandbox_body_with_host_probe() -> pack_sandbox_runner::SandboxBody {
    pack_sandbox_runner::body_with_probe(probe_host_fences())
}

/// A [`core_gate::types::LocalRunner`] wrapper around [`crate::runner::BoundedRunner`] that reads
/// in-force `sandbox.*` Settings in `read_bounds` and delegates `start` with a real
/// [`core_pack_api::runner::FenceLoadContext`] carrying this host's probed readiness result.
pub struct SandboxLocalRunner {
    inner: crate::runner::BoundedRunner,
    probe: pack_sandbox_runner::HostFenceProbe,
    foreign_fence: Option<core_pack_api::decls::setting::Value>,
    unproven_fence: Option<core_pack_api::decls::setting::Value>,
    unproven_fence_payment_keys: Option<core_pack_api::decls::setting::Value>,
    network: Option<core_pack_api::decls::setting::Value>,
}

impl SandboxLocalRunner {
    /// Wraps `interpreter` behind [`core_pack_api::runner::FENCE_IN_PROGRAM`] with `probe`.
    pub fn new(
        interpreter: Arc<dyn core_pack_api::runner::InProgramFence>,
        budget: crate::runner::RunnerBudget,
        probe: pack_sandbox_runner::HostFenceProbe,
    ) -> Result<SandboxLocalRunner, Refusal> {
        let runner = crate::runner::Runner::new(vec![(
            core_pack_api::runner::FENCE_IN_PROGRAM,
            interpreter,
        )])?;
        Ok(SandboxLocalRunner {
            inner: crate::runner::BoundedRunner { runner, budget },
            probe,
            foreign_fence: None,
            unproven_fence: None,
            unproven_fence_payment_keys: None,
            network: None,
        })
    }

    /// Wraps `interpreter` using host strong-fence capabilities from [`probe_host_fences`] and a
    /// readiness probe run directly against `interpreter`.
    pub fn with_host_probe(
        interpreter: Arc<dyn core_pack_api::runner::InProgramFence>,
        budget: crate::runner::RunnerBudget,
    ) -> Result<SandboxLocalRunner, Refusal> {
        let fences_here = probe_host_fences().fences_here();
        let readiness =
            pack_sandbox_runner::interpreter_pin::probe_fence_readiness(interpreter.as_ref()).ok();
        let probe = pack_sandbox_runner::HostFenceProbe::new(fences_here, readiness);
        Self::new(interpreter, budget, probe)
    }
}

impl core_gate::types::LocalRunner for SandboxLocalRunner {
    fn read_bounds(
        &mut self,
        in_force: &dyn Fn(&Name) -> Option<core_pack_api::decls::setting::Value>,
    ) {
        self.inner.read_bounds(in_force);
        self.foreign_fence = in_force(&pack_sandbox_runner::keys::FOREIGN_FENCE);
        self.unproven_fence = in_force(&pack_sandbox_runner::keys::UNPROVEN_FENCE);
        self.unproven_fence_payment_keys =
            in_force(&pack_sandbox_runner::keys::UNPROVEN_FENCE_PAYMENT_KEYS);
        self.network = in_force(&pack_sandbox_runner::keys::NETWORK);
    }

    fn observe_steps(&mut self, steps: Option<core_rows::time::StepHandle>) {
        self.inner.observe_steps(steps);
    }

    fn host_in_program_proved(&self) -> Option<bool> {
        Some(self.probe.in_program_proved())
    }

    fn start(
        &mut self,
        act: [u8; 32],
        instance: core_pack_api::RunnerInstance,
        start: &core_pack_api::RunnerStart,
        code: &[u8],
    ) -> core_pack_api::RunnerStep {
        let ctx = match core_pack_api::runner::take_fence_load_context() {
            Some(mut active) => {
                // A caller cannot override a missing or failed host probe.
                active.in_program_proved = self.probe.in_program_proved();
                active
            }
            None => core_pack_api::runner::OwnedFenceLoadContext {
                origin: core_pack_api::runner::guest_origin()
                    .unwrap_or(core_pack_api::runner::GuestOrigin::Foreign),
                start: start.clone(),
                foreign_fence: self.foreign_fence.clone(),
                unproven_fence: self.unproven_fence.clone(),
                unproven_fence_payment_keys: self.unproven_fence_payment_keys.clone(),
                network: self.network.clone(),
                in_program_proved: self.probe.in_program_proved(),
            },
        };
        core_pack_api::runner::with_fence_load_context(ctx, || {
            self.inner.start(act, instance, start, code)
        })
    }

    fn resume(
        &mut self,
        act: [u8; 32],
        resume: &core_pack_api::RunnerResume,
    ) -> core_pack_api::RunnerStep {
        self.inner.resume(act, resume)
    }

    fn drop_guest(&mut self, act: [u8; 32], drop: &core_pack_api::RunnerDrop) {
        self.inner.drop_guest(act, drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeMap;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn signal_and_host_eof_are_latched_before_bind_and_revoke_after_bind() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("prog");
        fs::write(&program, b"test").unwrap();
        let runner = PinnedBuild {
            hash: ContentHash::of(b"test"),
            program,
            args: vec![],
        };
        let spec = ChildSpec {
            policy: ChildPolicy::Organ,
            build: runner.hash,
            fence: PROCESS_FENCE,
            grant: Id::of(Purpose::new("test.sandbox_run.grant"), &[b"1"]),
            budget: budget(),
        };
        for reason in [StopReason::Signaled(libc::SIGTERM), StopReason::HostGone] {
            for bound in [false, true] {
                let supervisor = Arc::new(Supervisor::new(
                    vec![runner.clone()],
                    vec![Fence::process()],
                ));
                let (read, write) = make_host_death_pipe().unwrap();
                let guard =
                    CliSignalGuard::install((reason == StopReason::HostGone).then_some(read));
                if bound {
                    assert_eq!(guard.bind(Arc::clone(&supervisor), spec.grant, 0), None);
                }
                match reason {
                    StopReason::HostGone => drop(write),
                    StopReason::Signaled(sig) => handle_termination_signal(sig),
                }
                let deadline = Instant::now() + Duration::from_secs(2);
                while guard.stopped().is_none() || (bound && guard.target.lock().unwrap().is_some())
                {
                    assert!(
                        Instant::now() < deadline,
                        "watcher missed {reason:?}, bound={bound}"
                    );
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert_eq!(guard.stopped(), Some(reason));
                if bound {
                    drop(guard);
                    let refusal = supervisor.start(&spec).err().expect("grant still live");
                    assert_eq!(refusal.word, crate::child::CHILD_REVOKED);
                } else {
                    // Give the watcher a poll cycle to catch premature exit on an empty target.
                    std::thread::sleep(Duration::from_millis(20));
                    assert!(!guard.watcher.as_ref().unwrap().is_finished());
                    assert_eq!(guard.bind(supervisor, spec.grant, 0), Some(reason));
                }
            }
        }
    }

    // Guards against a guest request running a program outside the run folder.
    #[test]
    fn the_guest_runner_runs_no_program_outside_the_runs_folder() {
        // When its program ends, the runner kills every process its own process still has below it. In the process of
        // all tests those are the children of other tests, so it runs in a process of its own.
        const ALONE: &str = "ONEIRON_TEST_GUEST_RUNNER_ALONE";
        if std::env::var_os(ALONE).is_none() {
            let test =
                "sandbox_run::tests::the_guest_runner_runs_no_program_outside_the_runs_folder";
            let ran = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture"])
                .env(ALONE, "1")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&ran.stdout);
            assert!(
                ran.status.success() && said.contains("1 passed"),
                "{said}{}",
                String::from_utf8_lossy(&ran.stderr)
            );
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let run = dir.path().join("run");
        let sub = run.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let write = |at: &Path, word: &str| {
            fs::write(at, format!("#!/bin/sh\necho {word}\n")).unwrap();
            fs::set_permissions(at, fs::Permissions::from_mode(0o755)).unwrap();
        };
        write(&run.join("prog"), "inside");
        write(&sub.join("prog"), "outside");
        let (watch, _) = GuestWatch::new(false, false);
        let inside = run_one(&run, &["prog".to_string()], &watch);
        assert_eq!(inside["last"], "inside", "{inside}");
        let escaped = run_one(&run, &["sub/prog".to_string()], &watch);
        assert!(
            escaped["exit"].is_null()
                && escaped["last"]
                    .as_str()
                    .is_some_and(|last| last.contains(COMMAND_NOT_IN_RUN.as_str())),
            "{escaped}"
        );
    }

    #[test]
    fn build_bench_c4_sandbox_run_parses_and_narrows_memory_bytes_cap() {
        for bad in ["0", "-1", "abc", "18446744073709551616"] {
            let args = ["--sh", "--memory-bytes", bad, "/tmp", "true"];
            assert_eq!(main(&args), ExitCode::from(2));
        }
        let args = ["--memory-bytes", "67108864", "/tmp", "make"];
        let cap = shell_args(&args, None).unwrap().memory_bytes;
        let tight = with_memory_cap(admitted_budget(), cap);
        assert_eq!(tight.memory_bytes, 64 << 20);
        let large = ["--memory-bytes", "18446744073709551615", "/tmp", "make"];
        let cap = shell_args(&large, None).unwrap().memory_bytes;
        for budget in [shell_budget(), admitted_budget()] {
            let ceiling = budget.memory_bytes;
            assert_eq!(with_memory_cap(budget, cap).memory_bytes, ceiling);
        }

        #[cfg(target_os = "linux")]
        {
            // Echo the supervisor's single request frame only on an allocation refusal.
            let attempt = r#"import sys
try:
    bytearray(96 << 20)
except MemoryError:
    sys.stdout.buffer.write(sys.stdin.buffer.read1() or b'limited')
"#;
            let program = PathBuf::from("/usr/bin/python3");
            let probe = PinnedBuild {
                hash: ContentHash::of(&fs::read(&program).unwrap()),
                program,
                args: vec!["-I".into(), "-S".into(), "-c".into(), attempt.into()],
            };
            let disk = proofs_host::Machine::new();
            if let Some(fence) = Fence::landlock_run(&probe, readable(), disk.folder().into()) {
                let spec = ChildSpec {
                    policy: ChildPolicy::Guest,
                    build: probe.hash,
                    fence: LANDLOCK_RUN_FENCE,
                    grant: proofs_host::models::id("memory cap"),
                    budget: tight,
                };
                let supervisor = Supervisor::new(vec![probe], vec![fence]);
                let mut lease = supervisor.start(&spec).unwrap();
                assert_eq!(lease.step(b"limited").unwrap(), b"limited");
            } else {
                // Restricted test hosts may forbid new namespaces but still enforce RLIMIT_AS.
                let out = std::process::Command::new("prlimit")
                    .arg(format!("--as={}", tight.memory_bytes))
                    .arg(probe.program)
                    .args(probe.args)
                    .output()
                    .unwrap();
                assert!(out.status.success(), "{out:?}");
                assert_eq!(out.stdout, b"limited");
            }
        }
    }

    #[test]
    fn shell_flags_bind_host_fd_once_and_preserve_disclaim_on_either_side_of_sh() {
        for n in [0, 3, 5, 42] {
            let fd = n.to_string();
            let args = ["--host-fd", fd.as_str(), "/tmp", "echo ok"];
            assert_eq!(shell_args(&args, None).unwrap().host_fd, Some(n));
            assert!(shell_args(&args, Some(3)).is_none());
        }
        for bad in ["1", "2", "-1", "abc"] {
            assert!(shell_args(&["--host-fd", bad, "/tmp", "echo ok"], None).is_none());
        }
        let bare = &["/tmp/run", "echo hi"];
        let after = &["--disclaim-responsibility", "/tmp/run", "echo hi"];
        for (args, before, expected) in [
            (bare.as_slice(), false, false),
            (bare, true, true),
            (after, false, true),
        ] {
            assert_eq!(
                shell_args_with_disclaim(args, None, before)
                    .unwrap()
                    .disclaim_responsibility,
                expected
            );
        }
    }

    #[test]
    fn kern_procargs2_env_parser_matches_only_complete_env_entries() {
        let mut buf = 2i32.to_ne_bytes().to_vec();
        buf.extend_from_slice(b"/bin/sh\0\0\0sh\0ONEIRON_SANDBOX_RUN_TOKEN=decoy\0");
        buf.extend_from_slice(b"PATH=/usr/bin:/bin\0ONEIRON_SANDBOX_RUN_TOKEN=real1234\0\0");
        assert!(kern_procargs2_has_env(
            &buf,
            b"ONEIRON_SANDBOX_RUN_TOKEN=real1234"
        ));
        assert!(!kern_procargs2_has_env(
            &buf,
            b"ONEIRON_SANDBOX_RUN_TOKEN=decoy"
        ));
        assert!(!kern_procargs2_has_env(
            &buf,
            b"ONEIRON_SANDBOX_RUN_TOKEN=real123"
        ));
        assert!(!kern_procargs2_has_env(&buf[..3], b"PATH=/usr/bin:/bin"));
    }

    const OLD: ProcStartTime = ProcStartTime {
        sec: 1_700_000_000,
        usec: 400_000,
    };
    const RUN: KillBoundary = KillBoundary {
        self_pid: 200,
        self_pgid: 200,
        host_pid: Some(100),
        host_pgid: Some(100),
        run_start: ProcStartTime {
            sec: OLD.sec,
            usec: 500_000,
        },
    };
    const T1: ProcStartTime = ProcStartTime {
        sec: OLD.sec,
        usec: 600_000,
    };
    const T2: ProcStartTime = ProcStartTime {
        sec: OLD.sec + 1,
        usec: 100_000,
    };

    fn process(pid: i32, ppid: i32, pgid: i32, start: ProcStartTime) -> ObservedProc {
        ObservedProc {
            pid,
            ppid,
            pgid,
            start,
            zombie: false,
        }
    }

    fn tracked(original: &[ObservedProc]) -> DescendantState {
        let mut state = DescendantState::new(RUN);
        for &p in original {
            assert!(state.observe(p), "{p:?}");
        }
        state
    }

    type Table = BTreeMap<i32, ObservedProc>;

    fn snapshot(rows: impl IntoIterator<Item = ObservedProc>) -> Table {
        rows.into_iter().map(|p| (p.pid, p)).collect()
    }

    fn walk(state: &mut DescendantState, roots: &[i32], live: &Table) -> Vec<i32> {
        walk_descendants_with(
            roots,
            state,
            |pid| live.get(&pid).copied(),
            |parent| {
                Some(
                    live.values()
                        .filter(|p| p.ppid == parent)
                        .map(|p| p.pid)
                        .collect(),
                )
            },
            |group| {
                Some(
                    live.values()
                        .filter(|p| p.pgid == group)
                        .map(|p| p.pid)
                        .collect(),
                )
            },
        )
    }

    fn plan(state: &mut DescendantState, live: &Table) -> Vec<i32> {
        state
            .plan_targets(
                |pid| live.get(&pid).copied(),
                |group| Some(live.values().copied().filter(|p| p.pgid == group).collect()),
            )
            .into_iter()
            .map(SafeKillTarget::raw_kill_arg)
            .collect()
    }

    #[test]
    fn protected_or_stale_members_veto_the_group_but_leave_live_individual_targets() {
        let original = [
            process(401, 1, 401, T1),
            process(402, 200, 402, T1),
            process(403, 200, 200, T1),
            process(404, 200, 404, T1),
            process(405, 200, 405, T1),
        ];
        let mut state = tracked(&original);
        for (pid, parent) in [(-1, 0), (0, 0), (1, 0), (100, 1), (200, 100)] {
            assert!(!state.observe(process(pid, parent, pid, T1)));
            assert!(SafeKillTarget::pgid(&RUN, pid).is_none());
        }
        assert!(!state.observe(process(300, 200, 300, OLD)));
        let mut live = snapshot(original);
        live.insert(404, process(404, 1, 404, T2));
        live.insert(411, process(411, 401, 401, T1));
        live.insert(999, process(999, 1, 405, OLD));
        assert_eq!(
            plan(&mut state, &live),
            [-401, -402, 401, 402, 403, 405, 411]
        );
    }

    #[test]
    fn vanished_owners_never_authorize_reused_pids_or_groups() {
        let stranger = process(404, 1, 404, T2);
        let mut state = tracked(&[process(404, 200, 404, T1)]);
        assert!(!state.observe(stranger));
        let live = snapshot([stranger, process(409, 404, 404, T2)]);
        for _ in 0..2 {
            assert!(walk(&mut state, &[200, 404], &live).is_empty());
            assert!(state.tracked_pids().is_empty());
            assert!(state.tracked_pgids().is_empty());
            assert!(plan(&mut state, &live).is_empty());
        }

        let owner = process(505, 200, 505, T1);
        let newcomer = process(777, 1, 505, T2);
        let live = snapshot([newcomer]);
        for scan in [false, true] {
            let mut state = tracked(&[owner]);
            if scan {
                assert!(walk(&mut state, &[200], &live).is_empty());
                assert!(state.tracked_pgids().is_empty());
                assert!(state.tracked_pids().is_empty());
            }
            assert!(plan(&mut state, &live).is_empty());
            assert!(!state.contains_pid(777));
        }

        // The last member may also exit between PID lookup and group enumeration.
        let mut state = tracked(&[owner]);
        let earlier = snapshot([owner, newcomer]);
        let found = walk_descendants_with(
            &[200],
            &mut state,
            |pid| earlier.get(&pid).copied(),
            |_| Some(vec![]),
            |group| (group == 505).then(|| vec![777]),
        );
        assert!(found.is_empty());
        assert!(!state.contains_pid(777));

        let mut state = tracked(&[owner]);
        let targets = state.plan_targets(
            |pid| (pid == 505).then_some(owner),
            |group| (group == 505).then(|| vec![newcomer]),
        );
        assert!(
            targets
                .iter()
                .all(|t| !matches!(t.raw_kill_arg(), -505 | 777))
        );
        assert!(!state.contains_pid(777));
    }

    #[test]
    fn a_verified_parent_can_vouch_for_a_child_after_pid_reuse() {
        let mut state = tracked(&[
            process(404, 200, 404, T1),
            process(600, 200, 600, T1),
            process(601, 600, 600, T1),
        ]);
        let live = snapshot([
            process(601, 1, 600, T1),
            process(602, 601, 600, T2),
            process(404, 601, 600, T2),
        ]);
        let mut found = walk(&mut state, &[200], &live);
        found.sort_unstable();
        assert_eq!(found, [404, 602]);
        assert_eq!(plan(&mut state, &live), [-600, 404, 601, 602]);
    }

    #[test]
    fn only_a_live_parent_permission_error_allows_the_same_sandbox_sweep() {
        for parent in [-1, 0, 1, 100] {
            for rc in [-1, 0] {
                for errno in [
                    None,
                    Some(libc::EPERM),
                    Some(libc::ESRCH),
                    Some(libc::EINVAL),
                ] {
                    assert_eq!(
                        is_signal_zero_eperm_isolated(parent, rc, errno),
                        (parent, rc, errno) == (100, -1, Some(libc::EPERM))
                    );
                }
            }
        }

        let live = snapshot([
            process(100, 1, 100, T2),
            process(200, 100, 200, RUN.run_start),
            process(404, 1, 404, T2),
            process(801, 1, 801, T2),
            process(802, 1, 802, T2),
            ObservedProc {
                zombie: true,
                ..process(803, 1, 803, T2)
            },
            process(804, 1, 804, T2),
        ]);
        let scan = |state: &mut DescendantState, isolated| {
            scan_same_sandbox_with(
                state,
                isolated,
                501,
                || Some(live.keys().copied().collect()),
                |pid| Some((live[&pid], if pid == 802 { 502 } else { 501 })),
                |pid| !matches!(pid, 100 | 801),
            )
        };
        let mut state = tracked(&[]);
        assert!(scan(&mut state, false).is_empty());
        assert!(state.tracked_pids().is_empty());
        assert!(state.observe(process(404, 200, 404, T1)));
        assert_eq!(scan(&mut state, true), [404, 804]);
        assert_eq!(state.tracked_pids(), [404, 804]);
        assert_eq!(plan(&mut state, &live), [-404, -804, 404, 804]);
    }

    #[test]
    fn only_reaping_the_direct_child_disarms_the_watch() {
        let watch = GuestWatch::for_test(RUN);
        {
            let mut state = watch.descendants.lock().unwrap();
            assert!(state.observe_verified(
                process(410, 200, 200, T1),
                VerifiedDiscovery::DirectChildOfSelf
            ));
            assert!(state.observe_verified(
                process(420, 410, 420, T1),
                VerifiedDiscovery::ChildOfVerifiedParent
            ));
        }
        watch.child_pid.store(410, Ordering::SeqCst);
        for (reaped, expected, tracked) in [(420, 410, vec![410]), (410, 0, vec![])] {
            let mut batch = [reaped, 0].into_iter();
            watch.reap_children_with(|| batch.next().unwrap_or(0));
            assert_eq!(watch.child_pid.load(Ordering::SeqCst), expected);
            assert_eq!(watch.descendants.lock().unwrap().tracked_pids(), tracked);
        }
    }

    #[test]
    fn even_same_tick_pid_reuse_cannot_target_a_reaped_child() {
        for start in [T1, T2] {
            let mut state = tracked(&[]);
            assert!(state.observe_verified(
                process(410, 200, 200, T1),
                VerifiedDiscovery::DirectChildOfSelf
            ));
            let live = snapshot([process(410, 1, 999, start)]);
            assert!(walk(&mut state, &[200, 410], &live).is_empty());
            assert!(!state.contains_pid(410));
            assert!(plan(&mut state, &live).is_empty());
        }
        // waitid reports ECHILD for a live non-child.
        assert!(child_exited_unreaped(std::process::id()));
    }

    proptest! {
        #[test]
        fn walk_and_plan_never_adopt_unrelated_reused_pid_or_pgid(
            orig_specs in prop::collection::vec((300i32..600, 300i32..600, any::<bool>()), 1..12),
            stranger_base in 700i32..900,
        ) {
            let mut state = tracked(&[]);
            let mut live = Table::new();
            let mut groups = BTreeSet::new();
            let mut surviving = BTreeSet::new();
            for (pid, group, reused) in orig_specs {
                if live.contains_key(&pid) {
                    continue;
                }
                let original = process(pid, 200, group, T1);
                prop_assert!(state.observe(original));
                groups.insert(group);
                if reused {
                    live.insert(pid, process(pid, 1, group, T2));
                } else {
                    live.insert(pid, original);
                    surviving.insert(group);
                }
            }
            for (pid, &group) in (stranger_base..).zip(groups.difference(&surviving)) {
                live.insert(pid, process(pid, 1, group, T2));
            }
            walk(&mut state, &[200], &live);
            for pid in state.tracked_pids() {
                prop_assert!(surviving.contains(&live[&pid].pgid));
            }
            for arg in plan(&mut state, &live) {
                let group = if arg > 1 { live[&arg].pgid } else { -arg };
                prop_assert!(surviving.contains(&group));
            }
        }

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
            let run_start = ProcStartTime {
                sec: run_sec,
                usec: run_usec,
            };
            let boundary = KillBoundary {
                self_pid,
                self_pgid,
                host_pid,
                host_pgid,
                run_start,
            };
            let mut state = DescendantState::new(boundary);
            let mut live = Table::new();
            let mut reused_pids = BTreeSet::new();
            for (pid, pgid, sec, usec, zombie, reused) in candidates {
                let start = ProcStartTime { sec, usec };
                let observed = ObservedProc {
                    pid,
                    ppid: self_pid,
                    pgid,
                    start,
                    zombie,
                };
                let _ = state.observe(observed);
                let live_start = if reused {
                    if boundary.is_pid_allowed(pid) && start >= run_start {
                        reused_pids.insert(pid);
                    }
                    ProcStartTime {
                        sec: sec.saturating_add(1),
                        usec,
                    }
                } else {
                    reused_pids.remove(&pid);
                    start
                };
                live.insert(
                    pid,
                    ObservedProc {
                        start: live_start,
                        ..observed
                    },
                );
            }

            for arg in plan(&mut state, &live) {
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

    #[test]
    fn receipts_keep_proved_bytes_and_label_each_unproved_tracking_mode() {
        let fence = crate::child::SEATBELT_RUN_FENCE;
        let proved = FenceRecord::proved(fence.clone());
        let proved_shell = ShellReceipt {
            fence: fence.clone(),
            exit: Some(0),
            signal: None,
            last: "done".into(),
            out: vec!["done".into()],
            err: Vec::new(),
            admitted: String::new(),
            carried: String::new(),
            fence_record: proved.clone(),
        };

        let prog_inner = json!({"exit":0,"last":"done"});
        let receipts = |shell: &ShellReceipt| {
            [
                shell_receipt_json(shell, "echo done"),
                program_receipt_json(&fence, &shell.fence_record, "tool", &prog_inner),
            ]
        };
        let [shell, program] = receipts(&proved_shell);
        let expected = json!({"fence":"host.fence.macos_seatbelt_run","fence_proved":true,
            "command":"tool","exit":0,"last":"done"});
        assert_eq!(program.to_string(), expected.to_string());
        let expected = json!({"fence":"host.fence.macos_seatbelt_run","fence_proved":true,
            "command":"echo done","exit":0,"last":"done","out":["done"],"err":[],"admitted":"","carried":""});
        assert_eq!(shell.to_string(), expected.to_string());
        use UnfencedTracking::*;
        for (tracking, label) in [
            (Public, "public"),
            (PublicAndResponsible, "public_and_responsible"),
            (PublicFallbackUnavailable, "public_fallback_unavailable"),
        ] {
            let shell = ShellReceipt {
                fence_record: FenceRecord::unproven_with_tracking(
                    fence.clone(),
                    "seatbelt unproved",
                    tracking,
                ),
                ..proved_shell.clone()
            };
            for receipt in receipts(&shell) {
                assert_eq!(receipt["fence_proved"], false);
                assert_eq!(
                    receipt["fence_badge"],
                    crate::child::FENCE_UNPROVEN_BADGE.as_str()
                );
                assert_eq!(receipt["tracking"], label);
            }
        }
    }

    #[test]
    fn responsible_scan_checks_disclaim_uid_birth_and_identity_before_adopting() {
        let mut state = tracked(&[]);
        let inactive = scan_responsible_with(
            None,
            &mut state,
            501,
            || panic!("listed PIDs"),
            |_| panic!("read process"),
            |_| panic!("read responsible PID"),
        );
        assert!(inactive.is_empty());

        let queried = std::cell::Cell::new(false);
        let found = scan_responsible_with(
            Some(600),
            &mut state,
            501,
            || Some(vec![1, 100, 200, 600, 701, 702, 703, 704, 705, 706]),
            |pid| {
                let start = match pid {
                    703 => OLD,
                    706 if queried.replace(true) => T2,
                    _ => T1,
                };
                let mut p = process(pid, 1, pid, start);
                p.zombie = pid == 704;
                Some((p, if pid == 702 { 502 } else { 501 }))
            },
            |pid| Some(if pid == 705 { 705 } else { 600 }),
        );
        assert_eq!(found, [701]);
        assert_eq!(
            plan(&mut state, &snapshot([process(701, 1, 701, T1)])),
            [-701, 701]
        );
        assert!(plan(&mut state, &snapshot([process(701, 1, 701, T2)])).is_empty());
    }

    use core_gate::types::LocalRunner;
    use core_pack_api::decls::setting::Value as Setting;
    use core_pack_api::runner::{
        self, FENCE_IN_PROGRAM, FenceLoadContext, GuestOrigin, GuestStep, ImportAnswer,
        InProgramFence, InProgramGuest, OwnedFenceLoadContext, RunnerInstance, RunnerManifest,
        RunnerStart, RunnerStep, with_fence_load_context, with_guest_origin, with_manifest,
    };
    use pack_sandbox_runner::fence_choice::FencesHere;
    use pack_sandbox_runner::forms::{GuestProgram, Op};
    use pack_sandbox_runner::{HostFenceProbe, InProgram, keys, values, words};

    fn fuel(amount: u64) -> crate::runner::RunnerBudget {
        crate::runner::RunnerBudget {
            fuel: amount,
            step: Duration::from_secs(5),
            setting: Name::new("test.fuel"),
        }
    }

    #[test]
    fn host_fences_require_character_devices_and_effective_exec_permission() {
        use std::os::unix::fs::MetadataExt;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let dirs = [dir.to_owned()];
        let probe = |path: &Path| probe_host_fences_with(path, &dirs, &InProgram::default());
        let missing = dir.join("missing");
        let device = Path::new("/dev/null");
        assert_eq!(probe(&missing).fences_here(), FencesHere::default());
        assert!(!probe(dir).fences_here().kvm_device);
        assert!(probe(device).fences_here().kvm_device);
        assert!(
            !probe_host_fences_with(&missing, &dirs, &InProgram::with_memory_bytes(4))
                .in_program_proved()
        );

        let fake = dir.join("kvm");
        fs::write(&fake, b"").unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o666)).unwrap();
        assert!(!probe(&fake).fences_here().kvm_device);
        fs::create_dir(dir.join("runc")).unwrap();
        let bins = [dir.join("firecracker"), dir.join("podman")];
        for file in &bins {
            fs::write(file, b"#!/bin/sh\n").unwrap();
        }
        let root = fs::metadata(&bins[0]).unwrap().uid() == 0;
        for mode in [0o644, 0o001, 0o755] {
            if mode == 0o001 && root {
                continue;
            }
            for file in &bins {
                fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
            }
            let executable = mode == 0o755;
            for (path, kvm_device) in [(fake.as_path(), false), (device, true)] {
                let host = probe(path);
                assert_eq!(
                    host.fences_here(),
                    FencesHere {
                        kvm_device,
                        microvm_installed: executable,
                        container: executable
                    }
                );
                assert!(host.in_program_proved());
            }
        }
        let cached = probe_host_fences();
        assert!(cached.in_program_proved());
        assert_eq!(sandbox_body_with_host_probe().probe(), cached);
    }

    #[test]
    fn a_proved_interpreter_accepts_own_work_but_cannot_supply_a_foreign_fence() {
        let healthy = Arc::new(InProgram::default());
        let bare = probe_host_fences_with(Path::new("/dev/null/missing"), &[], &healthy);
        assert_eq!(bare.fences_here(), FencesHere::default());
        let mut explicit = SandboxLocalRunner::new(healthy.clone(), fuel(10_000), bare).unwrap();
        explicit.read_bounds(&|key| {
            let setting = if *key == keys::FOREIGN_FENCE {
                values::MICROVM_ELSE_CONTAINER
            } else if *key == keys::UNPROVEN_FENCE {
                values::REFUSE
            } else if *key == keys::NETWORK {
                values::RELAY
            } else {
                return None;
            };
            Some(Setting::Name(Name::new(setting)))
        });
        let mut probed = SandboxLocalRunner::with_host_probe(healthy, fuel(10_000)).unwrap();
        probed.read_bounds(&|key| {
            (*key == keys::UNPROVEN_FENCE).then(|| Setting::Name(Name::new(values::REFUSE)))
        });
        let code = GuestProgram::new(vec![], vec![Op::Input, Op::Done]).encode();
        let hash = ContentHash::of(&code);
        let start = RunnerStart::new(hash, b"hello".to_vec(), FENCE_IN_PROGRAM, vec![]);
        let run = |runner: &mut SandboxLocalRunner, origin, id| {
            with_manifest(|| {
                with_guest_origin(origin, || {
                    runner.start([1; 32], RunnerInstance::new([id; 32]), &start, &code)
                })
            })
        };
        for runner in [&mut explicit, &mut probed] {
            assert_eq!(runner.host_in_program_proved(), Some(true));
            let (step, record) = run(runner, GuestOrigin::Own, 2);
            assert_eq!(
                step,
                RunnerStep::Done {
                    output: b"hello".to_vec()
                }
            );
            let manifest = record.unwrap();
            assert!(manifest.proved && manifest.labels.is_empty());
            assert_eq!(manifest.guest, hash);
        }
        let (step, manifest) = run(&mut explicit, GuestOrigin::Foreign, 3);
        assert_eq!(
            step,
            RunnerStep::Trapped {
                word: words::FENCE_NOT_ADMITTED_HERE
            }
        );
        assert!(manifest.is_none());
    }

    struct Echo(Vec<u8>);
    impl InProgramGuest for Echo {
        fn step(&mut self, _: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
            GuestStep::Done {
                output: std::mem::take(&mut self.0),
            }
        }
    }

    #[test]
    fn a_start_cannot_override_a_failed_host_probe() {
        struct Custom(Mutex<Option<bool>>);
        impl InProgramFence for Custom {
            fn load(
                &self,
                _: &[u8],
                _: &[u8],
                _: &mut u64,
            ) -> Result<Box<dyn InProgramGuest>, Name> {
                Err(words::FENCE_NOT_ADMITTED_HERE)
            }
            fn load_with_context(
                &self,
                ctx: &FenceLoadContext<'_>,
                _: &[u8],
                _: &[u8],
                _: &mut u64,
            ) -> Result<Box<dyn InProgramGuest>, Name> {
                *self.0.lock().unwrap() = Some(ctx.in_program_proved);
                Ok(Box::new(Echo(b"custom".to_vec())))
            }
        }
        assert!(probe_host_fences().in_program_proved());
        let mut failed = SandboxLocalRunner::new(
            Arc::new(InProgram::default()),
            fuel(10_000),
            HostFenceProbe::default(),
        )
        .unwrap();
        let tiny = Arc::new(InProgram::with_memory_bytes(4));
        let tiny = SandboxLocalRunner::with_host_probe(tiny, fuel(10_000)).unwrap();
        assert_eq!(tiny.host_in_program_proved(), Some(false));
        let custom = Arc::new(Custom(Mutex::new(None)));
        let mut supplied =
            SandboxLocalRunner::with_host_probe(custom.clone(), fuel(10_000)).unwrap();
        let spoof = |runner: &mut SandboxLocalRunner, code: &[u8], unproven_fence| {
            assert_eq!(runner.host_in_program_proved(), Some(false));
            let start = RunnerStart::new(ContentHash::of(code), vec![], FENCE_IN_PROGRAM, vec![]);
            let ctx = OwnedFenceLoadContext {
                origin: GuestOrigin::Own,
                start: start.clone(),
                foreign_fence: None,
                unproven_fence,
                unproven_fence_payment_keys: None,
                network: None,
                in_program_proved: true,
            };
            with_manifest(|| {
                with_fence_load_context(ctx, || {
                    runner.start([1; 32], RunnerInstance::new([2; 32]), &start, code)
                })
            })
        };
        let code = GuestProgram::new(vec![], vec![Op::Input, Op::Done]).encode();
        let (step, manifest) = spoof(
            &mut failed,
            &code,
            Some(Setting::Name(Name::new(values::REFUSE))),
        );
        assert_eq!(
            step,
            RunnerStep::Trapped {
                word: words::UNPROVEN_FENCE_REFUSED
            }
        );
        assert!(manifest.is_none());
        let (step, _) = spoof(&mut supplied, b"c", None);
        assert_eq!(
            step,
            RunnerStep::Done {
                output: b"custom".to_vec()
            }
        );
        assert_eq!(*custom.0.lock().unwrap(), Some(false));
    }

    #[test]
    fn legacy_fence_through_gate_runner_call_uses_host_probe_not_caller_tls() {
        use core_pack_api::decls::checkin::classes;
        use core_pack_api::rows::scope::Place;
        use core_pack_api::rows::store::View;
        use core_pack_api::{
            ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
            HookOutcome, HookPoint, Pin, PortCall, Undo, VerbDecl, Version,
        };
        use pack_sandbox_runner::interpreter_pin::probe_in_program_readiness;
        use pack_sandbox_runner::labels;
        use proofs_host::{Build, Vault};

        const PACK: Name = Name::new("legacy_caller");
        const RUN: Name = Name::new("legacy_caller.run");
        const EFFECT: Name = Name::new("legacy_caller.rows");
        const FORM: Name = Name::new("legacy_caller.form.any");
        const UNREADABLE: Name = Name::new("legacy_caller.unreadable");

        struct LegacyEchoFence;
        // A legacy fence leaves manifest recording to the host.
        impl InProgramFence for LegacyEchoFence {
            fn load(
                &self,
                _code: &[u8],
                input: &[u8],
                _fuel: &mut u64,
            ) -> Result<Box<dyn InProgramGuest>, Name> {
                Ok(Box::new(Echo(input.to_vec())))
            }
        }

        fn caller_decl() -> Declaration {
            let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
            d.body = BodyForm::Compiled;
            d.effects = vec![EffectDecl {
                name: EFFECT,
                guarded: false,
            }];
            let mut run = VerbDecl::write(
                RUN,
                FORM,
                FORM,
                classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[EFFECT],
            )
            .calling(runner::PORT, runner::START)
            .calling(runner::PORT, runner::RESUME)
            .calling(runner::PORT, runner::DROP);
            run.answer_not_kept = true;
            d.verbs = vec![run];
            d.words.error_words = vec![UNREADABLE];
            d
        }

        struct CallerBody {
            declaration: Declaration,
            spoof: Option<bool>,
            input: Vec<u8>,
        }

        impl CompiledBody for CallerBody {
            fn pin(&self) -> Pin {
                self.declaration.pin()
            }

            fn call(
                &self,
                _name: &Name,
                _cx: &ActContext,
                _view: &dyn View,
                _input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                let guest = ContentHash(core.stage_blob(b"legacy-guest")?.0);
                let start = RunnerStart::new(guest, self.input.clone(), FENCE_IN_PROGRAM, vec![]);
                let bytes = start.encode();
                let start_call = || {
                    core.call_port(&PortCall::new(runner::PORT, runner::START), &bytes, None)
                        .answered()
                };
                let (answered, manifest) = runner::with_manifest(|| {
                    runner::with_guest_origin(GuestOrigin::Own, || match self.spoof {
                        Some(flag) => runner::with_in_program_proved(flag, start_call),
                        None => start_call(),
                    })
                });

                let step = RunnerStep::read(&answered?).expect("runner answer");
                let output = postcard::to_allocvec(&(step, manifest)).unwrap();
                Ok(Answer {
                    output,
                    ..Answer::default()
                })
            }

            fn hook(
                &self,
                _hook: &Name,
                _cx: &ActContext,
                _view: &dyn View,
                _point: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Err(Refusal::new(UNREADABLE, "caller declares no hooks"))
            }
        }

        let healthy = probe_in_program_readiness(&InProgram::default()).unwrap();
        for (probe, spoof, input, proved) in [
            (
                HostFenceProbe::default(),
                Some(true),
                b"spoof".as_slice(),
                false,
            ),
            (
                HostFenceProbe::new(FencesHere::default(), Some(healthy)),
                None,
                b"proved",
                true,
            ),
        ] {
            let decl = caller_decl();
            let build = Build::default()
                .with_pack(
                    pack_sandbox_runner::declaration(),
                    pack_sandbox_runner::body_with_probe(probe),
                )
                .with_pack(
                    decl.clone(),
                    CallerBody {
                        declaration: decl.clone(),
                        spoof,
                        input: input.to_vec(),
                    },
                )
                .opening_with(move |opening| {
                    opening.ports.runner = Some(Box::new(
                        SandboxLocalRunner::new(Arc::new(LegacyEchoFence), fuel(100_000), probe)
                            .expect("construct SandboxLocalRunner"),
                    ));
                });
            let mut vault = Vault::open(build);
            vault.install(&pack_sandbox_runner::declaration());
            vault.install(&decl);
            let place = Place::whole_world(Id::of(
                Purpose::new("host.sandbox_run.legacy_runner_call"),
                &[b"home"],
            ));

            let (step, record): (RunnerStep, Option<RunnerManifest>) = vault.owner(RUN, &(), place);
            assert_eq!(
                step,
                RunnerStep::Done {
                    output: input.to_vec()
                }
            );
            let manifest = record.unwrap();
            assert_eq!(manifest.fence, FENCE_IN_PROGRAM);
            assert_eq!(manifest.proved, proved);
            let expected = if proved {
                vec![]
            } else {
                vec![labels::FENCE_UNPROVEN]
            };
            assert_eq!(manifest.labels, expected);
            assert_eq!(manifest.guest, ContentHash::of(b"legacy-guest"));
        }
    }
}
