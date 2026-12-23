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
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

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

fn shell_args<'a>(rest: &'a [&'a str]) -> Option<Shell<'a>> {
    let mut shell = Shell { plain: false, keep: 20, run: "", line: "", pairs: &[], admit: Admitted::default(), carry: Carriage::default() };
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

/// [`fenced_shell`] for a seat's run with its carriage (row seat-sandbox-green-behind-fence): the fence also carries
/// the git folder its worktree commits into, the seats' side of the door with this program, and the seat's key folder.
pub fn fenced_shell_carrying(run: &Path, line: &str, pairs: &[&str], keep: usize, admit: &Admitted, carry: &Carriage) -> Result<ShellReceipt, Refusal> {
    let runner = match std::env::current_exe().and_then(|exe| Ok((std::fs::read(&exe)?, exe))) {
        Ok((bytes, program)) => PinnedBuild { hash: ContentHash::of(&bytes), program, args: vec!["sandbox-guest".into(), run.display().to_string(), "--sh".into()] },
        Err(e) => return Err(Refusal::new(crate::child::FENCE_NOT_PROVED, format!("this program's own build was not read: {e}"))),
    };
    let mut folders = Vec::new();
    for folder in admit.reads.iter().chain(&admit.writes).chain(&admit.tmp) {
        match std::fs::canonicalize(folder) {
            Ok(real) => folders.push(real),
            Err(e) => return Err(Refusal::new(crate::child::FENCE_NOT_PROVED, format!("the admitted folder {} is no folder of this machine: {e}", folder.display()))),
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
    let supervisor = Supervisor::new(vec![runner.clone()], fence.into_iter().collect());
    let grant = Id::of(
        Purpose::new("host.sandbox_run"),
        &[run.as_os_str().as_encoded_bytes()],
    );
    let spec = ChildSpec {
        policy: ChildPolicy::Guest,
        build: runner.hash,
        fence: fence_name.clone(),
        grant,
        budget,
    };
    let mut lease = supervisor.start(&spec)?;
    let fence_record = lease.fence_record().clone();
    let keep = keep.to_string();
    let message = [keep.as_str(), line]
        .into_iter()
        .chain(pairs.iter().copied())
        .collect::<Vec<_>>()
        .join("\0");
    let answer = lease.step(message.as_bytes())?;
    let _ = lease.reap();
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

fn shell_main(shell: &Shell) -> ExitCode {
    let Ok(run) = std::fs::canonicalize(shell.run) else {
        eprintln!("the run's folder {} is no folder of this machine", shell.run);
        return ExitCode::from(2);
    };
    match fenced_shell_carrying(&run, shell.line, shell.pairs, shell.keep, &shell.admit, &shell.carry) {
        Err(refusal) if shell.plain => {
            println!("{}: {}", refusal.word, refusal.why);
            ExitCode::from(3)
        }
        Err(refusal) => refused(&refusal),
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
    if let ["--sh", rest @ ..] = rest {
        let Some(shell) = shell_args(rest) else {
            eprintln!("usage: sandbox-run --sh [--plain] [--keep <n>] [--admit <set>] [--carry <words>] <run folder> <command line> [<NAME=value>...]");
            return ExitCode::from(2);
        };
        return shell_main(&shell);
    }
    let (process, rest) = match rest {
        ["--fence", "process", rest @ ..] => (true, rest),
        rest => (false, rest),
    };
    let [run, command, args @ ..] = rest else {
        eprintln!("usage: sandbox-run [--fence process] <run folder> <program in it> [<args>...]");
        return ExitCode::from(2);
    };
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
    let supervisor = Supervisor::new(vec![runner.clone()], fence.into_iter().collect());
    let grant = Id::of(
        Purpose::new("host.sandbox_run"),
        &[run.as_os_str().as_encoded_bytes()],
    );
    let spec = ChildSpec {
        policy: ChildPolicy::Guest,
        build: runner.hash,
        fence: name.clone(),
        grant,
        budget: budget(),
    };
    let mut lease = match supervisor.start(&spec) {
        Ok(lease) => lease,
        Err(refusal) => return refused(&refusal),
    };
    let fence_record = lease.fence_record().clone();
    let message = std::iter::once(*command)
        .chain(args.iter().copied())
        .collect::<Vec<_>>()
        .join("\0");
    let answer = match lease.step(message.as_bytes()) {
        Ok(answer) => answer,
        Err(refusal) => return refused(&refusal),
    };
    let _ = lease.reap();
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

/// `sandbox-guest <run folder>`: the guest's runner behind the fence. It reads one request from its pipe (a tag, then
/// the program's name and its arguments, each ended by a zero byte but the last), runs that program of the run's folder
/// with the folder as its working folder and no environment, and answers the tag and the receipt.
pub fn guest(run: &str, shell: bool) -> ExitCode {
    let mut input = std::io::stdin().lock();
    let mut request = Vec::new();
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
    if request.len() < 16 {
        return ExitCode::from(1);
    }
    let (tag, message) = request.split_at(16);
    let words: Vec<String> = message.split(|b| *b == 0).map(|w| String::from_utf8_lossy(w).into_owned()).collect();
    let receipt = if shell { run_shell(Path::new(run), &words) } else { run_one(Path::new(run), &words) };
    let mut out = std::io::stdout().lock();
    let sent = out.write_all(&frames(&[tag, receipt.to_string().as_bytes()].concat(), FRAME_BYTES)).and_then(|()| out.flush());
    if sent.is_ok() { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

/// The shell mode's run: the words are how many lines to keep, the command line and its `NAME=value` pairs; the
/// system's `sh` runs the line in the run's folder with those pairs alone (and the system's `PATH` if none names one).
fn run_shell(run: &Path, words: &[String]) -> serde_json::Value {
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
    for pair in pairs {
        if let Some((name, value)) = pair.split_once('=') {
            command.env(name, value);
        }
    }
    let output = command.spawn().and_then(|mut child| {
        drop(child.stdin.take());
        child.wait_with_output()
    });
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

fn run_one(run: &Path, words: &[String]) -> serde_json::Value {
    let Some((command, args)) = words.split_first().filter(|(c, _)| plain(c)) else {
        return json!({"exit": null, "last": format!("{COMMAND_NOT_IN_RUN}: no program of the run's folder was named")});
    };
    // Its input is a pipe closed at once: behind the fence there is no `/dev/null` to open.
    let piped = std::process::Stdio::piped;
    let started = std::process::Command::new(run.join(command)).args(args).env_clear().current_dir(run).stdin(piped()).stdout(piped()).stderr(piped()).spawn();
    let output = started.and_then(|mut child| {
        drop(child.stdin.take());
        child.wait_with_output()
    });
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
