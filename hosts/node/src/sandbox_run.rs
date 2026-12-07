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
//!
//! One line of JSON: `{"fence", "command", "exit", "last"}`; exit 0 when the command ran (whatever its own exit),
//! 3 with the refusal's word when nothing ran, 2 for a usage.

use crate::child::{ChildBudget, ChildPolicy, ChildSpec, Fence, LANDLOCK_RUN_FENCE, PROCESS_FENCE, PinnedBuild, Supervisor};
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
    let mut roots: Vec<PathBuf> = Vec::new();
    for folder in READABLE {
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

/// `sandbox-run`: runs one program of the run's folder behind the fence and prints its receipt.
pub fn main(rest: &[&str]) -> ExitCode {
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
        (Fence::landlock_run(&runner, readable(), run.clone()), LANDLOCK_RUN_FENCE)
    };
    let supervisor = Supervisor::new(vec![runner.clone()], fence.into_iter().collect());
    let grant = Id::of(Purpose::new("host.sandbox_run"), &[run.as_os_str().as_encoded_bytes()]);
    let spec = ChildSpec { policy: ChildPolicy::Guest, build: runner.hash, fence: name.clone(), grant, budget: budget() };
    let mut lease = match supervisor.start(&spec) {
        Ok(lease) => lease,
        Err(refusal) => return refused(&refusal),
    };
    let message = std::iter::once(*command).chain(args.iter().copied()).collect::<Vec<_>>().join("\0");
    let answer = match lease.step(message.as_bytes()) {
        Ok(answer) => answer,
        Err(refusal) => return refused(&refusal),
    };
    let _ = lease.reap();
    let receipt: serde_json::Value = serde_json::from_slice(&answer).unwrap_or_else(|_| json!({"exit": null, "last": String::from_utf8_lossy(&answer)}));
    println!("{}", json!({"fence": name.as_str(), "command": command, "exit": receipt["exit"], "last": receipt["last"]}));
    ExitCode::SUCCESS
}

/// A file name with no folder in it.
fn plain(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\0')
}

/// `sandbox-guest <run folder>`: the guest's runner behind the fence. It reads one request from its pipe (a tag, then
/// the program's name and its arguments, each ended by a zero byte but the last), runs that program of the run's folder
/// with the folder as its working folder and no environment, and answers the tag and the receipt.
pub fn guest(run: &str) -> ExitCode {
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
    let receipt = run_one(Path::new(run), &words);
    let mut out = std::io::stdout().lock();
    let sent = out.write_all(&frames(&[tag, receipt.to_string().as_bytes()].concat(), FRAME_BYTES)).and_then(|()| out.flush());
    if sent.is_ok() { ExitCode::SUCCESS } else { ExitCode::from(1) }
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
