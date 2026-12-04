//! The host's supervisor of the processes it starts (the plan for the blocked packs, "Host starts a process"; needs
//! G32 and G23). One supervisor, two policies: an organ ([`ChildPolicy::Organ`]: a trusted build a declaration pins,
//! G32) and a guest's runner ([`ChildPolicy::Guest`]: code that is not the engine's own, G23).
//!
//! What a child is handed, and nothing else: the bytes of the build this host declared when the supervisor was made
//! ([`PinnedBuild`], checked against its pin at every start), the host's own arguments for it, behind a fence this
//! host proved ([`Fence`]), and one private pipe of frames (`core_pack::organ::frames`): its standard input and
//! output. A call names a build by its pin and a fence by its name; it can NOT name a program, a path, an argument, an
//! environment variable or a network, so a capability reaches a child only as a message the caller writes into the
//! pipe from what the Gate judged. The child inherits no environment, its working folder is `/`, its error output goes
//! nowhere, and every handle the host opened through the standard library (the Store's files, the keystore, a socket)
//! is closed at its start (the library opens each with close-on-exec).
//!
//! The deadline of each step and the kill are the host's alone: a step that runs past its time or answers more bytes
//! than its budget ends the child, killed and reaped before the step answers. A lease dropped, cancelled or revoked
//! ([`Supervisor::revoke`]) ends its child the same way: a child never outlives its lease or the Grant it ran under.
//!
//! What the process fence does NOT do (it is not a sandbox, and a guest is never started behind it): it does not stop
//! the child from opening a file the host's user can open or a network connection, and a process the child started
//! that left the child's process group is not killed with it (on Linux the host kills the whole group; elsewhere
//! only the child). A descriptor that the host's own process was handed open by
//! whatever started it is not closed. A start resolves the build through `/proc/self/fd`: on a machine without it,
//! every start is refused. The Landlock fence of Linux ([`Fence::landlock`]) confines a child: it holds a guest.

use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_pack::organ::{FRAME_HEADER, frames, read_message};
use core_pack_api::ContentHash;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

/// The call names a build this host did not declare.
pub const CHILD_BUILD_NOT_DECLARED: Name = Name::new("host.child_build_not_declared");
/// The bytes of the declared build's program are not the bytes its pin names: nothing was started.
pub const CHILD_BUILD_NOT_PINNED: Name = Name::new("host.child_build_not_pinned");
/// The fence asked for is not one this host proved, or it does not confine a guest: nothing was started or run.
pub const FENCE_NOT_PROVED: Name = Name::new("host.fence_not_proved");
/// The operating system did not start the process.
pub const CHILD_NOT_STARTED: Name = Name::new("host.child_not_started");
/// A step ran past its time or answered more bytes than its budget; the child is ended.
pub const CHILD_OUT_OF_BUDGET: Name = Name::new("host.child_out_of_budget");
/// The child ended, closed its pipe, or answered bytes that are no frames; the child is ended.
pub const CHILD_ENDED: Name = Name::new("host.child_ended");
/// The Grant the child ran under was taken back; the child is ended.
pub const CHILD_REVOKED: Name = Name::new("host.child_revoked");

/// The name of the process fence ([`Fence::process`]).
pub const PROCESS_FENCE: Name = Name::new("host.fence.process");
/// The name of the Landlock fence of Linux ([`Fence::landlock`]).
pub const LANDLOCK_FENCE: Name = Name::new("host.fence.linux_landlock");

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
mod linux;

/// One build this host may start: the program's path on this machine, pinned by the plain hash of its bytes (an
/// organ's `OrganBuild::hash`), and the host's own arguments for it. Declared when the supervisor is made; a call
/// adds no argument and names no path.
#[derive(Clone, Debug)]
pub struct PinnedBuild {
    pub hash: ContentHash,
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// A fence this host proved it puts around a child. The only fences are the ones made here, so a fence that was not
/// proved on this machine cannot be handed to a supervisor.
#[derive(Clone, Debug)]
pub struct Fence {
    name: Name,
    /// The folders a child may read and run programs from, for a fence that confines it; `None` for one that does
    /// not. Only a fence that confines a child may hold a guest.
    readable: Option<Vec<PathBuf>>,
}

impl Fence {
    /// The process fence: a process of its own, in a process group of its own, with no environment, the working
    /// folder `/`, standard error to nowhere, and none of the host's handles. It confines nothing (the module's
    /// doc says what it does not do), so it holds an organ and never a guest.
    pub fn process() -> Fence {
        Fence { name: PROCESS_FENCE, readable: None }
    }

    /// The Landlock fence of Linux, when it is proved on this machine: the process fence, and the child reads and
    /// runs only what lies beneath `readable` and its own program, writes no file, reaches no network, makes no Unix
    /// socket, signals no process and reaches no abstract socket outside its own domain, leaves not its process
    /// group, and gains no privilege (`child/linux.rs` says what it does not stop). Proved by starting `probe` (a build of the host's that waits on its input) behind it:
    /// every step of the fence must succeed, and the probe must run in a network namespace of its own with no new
    /// privileges. `None` where any of it fails: Landlock older than version 6 or absent, no user namespace, another
    /// system or processor.
    pub fn landlock(probe: &PinnedBuild, readable: Vec<PathBuf>) -> Option<Fence> {
        let fence = Fence { name: LANDLOCK_FENCE, readable: Some(readable) };
        let supervisor = Supervisor::new(vec![probe.clone()], vec![fence.clone()]);
        let budget = ChildBudget { step: Duration::from_secs(5), answer_bytes: 0, frame_bytes: 1, setting: LANDLOCK_FENCE };
        let grant = Id::of(core_base::fingerprint::Purpose::new("host.fence_proof"), &[]);
        let spec = ChildSpec { policy: ChildPolicy::Guest, build: probe.hash, fence: LANDLOCK_FENCE, grant, budget };
        let lease = supervisor.start(&spec).ok()?;
        let read = |pid: &str, what: &str| std::fs::read_link(format!("/proc/{pid}/ns/{what}")).ok();
        let pid = lease.process_id().to_string();
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        let no_new_privileges = status.lines().any(|line| line.split_whitespace().eq(["NoNewPrivs:", "1"]));
        let own_network = read(&pid, "net").is_some_and(|net| Some(net) != read("self", "net"));
        (no_new_privileges && own_network).then_some(fence)
    }

    pub fn name(&self) -> &Name {
        &self.name
    }

    /// Whether it keeps a child from what the host's user may reach: only such a fence holds a guest.
    pub fn confines(&self) -> bool {
        self.readable.is_some()
    }

    /// Puts this fence's steps into `command`, for `program`; gives what must stay open until the child started.
    fn confine(&self, command: &mut Command, program: &File) -> std::io::Result<Option<OwnedFd>> {
        self.readable.as_ref().map(|readable| confine(command, readable, program)).transpose()
    }
}

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
fn confine(command: &mut Command, readable: &[PathBuf], program: &File) -> std::io::Result<OwnedFd> {
    let ruleset = linux::ruleset(readable, program)?;
    let raw = ruleset.as_raw_fd();
    #[allow(unsafe_code)] // the step runs in the child between its fork and its exec
    // SAFETY: `linux::enter` makes system calls only: it allocates nothing and takes no lock.
    unsafe {
        command.pre_exec(move || linux::enter(raw));
    }
    Ok(ruleset)
}

#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
fn confine(_: &mut Command, _: &[PathBuf], _: &File) -> std::io::Result<OwnedFd> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
use linux::kill_group;

/// Elsewhere the host kills the process it started, not a process that one started in turn.
#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
fn kill_group(_: u32) {}

/// Which of the two policies a child runs under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildPolicy {
    /// A trusted build a declaration pins (an organ, G32): behind any fence this host proved.
    Organ,
    /// The runner of code that is not the engine's own (G23): only behind a proved fence that confines it.
    Guest,
}

/// The bounds of every step of a child, read by the caller from the Settings the judged call is under.
#[derive(Clone, Debug)]
pub struct ChildBudget {
    /// How long one step may take, from its message sent to its answer read.
    pub step: Duration,
    /// How many bytes one answer may hold.
    pub answer_bytes: u64,
    /// How many bytes one frame of the pipe may hold, both ways.
    pub frame_bytes: u32,
    /// The Setting that would let a longer or larger step through; a refusal for the budget names it.
    pub setting: Name,
}

/// What a judged call asks the host to start. It names no program, path, argument, variable or network.
#[derive(Clone, Debug)]
pub struct ChildSpec {
    pub policy: ChildPolicy,
    /// The pin of a build the host declared.
    pub build: ContentHash,
    /// The name of a fence the host proved.
    pub fence: Name,
    /// The Grant the judged call runs under: taking it back ends the child ([`Supervisor::revoke`]).
    pub grant: Id,
    pub budget: ChildBudget,
}

/// The one process of a lease, shared with the supervisor so that a revoke can end it.
struct Running {
    child: Mutex<Child>,
    grant: Id,
    revoked: AtomicBool,
    /// Whether the child was reaped: from then on its number is not its own, and its group is killed no more.
    reaped: AtomicBool,
}

impl Running {
    fn child(&self) -> MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Kills the process and every process of its group (on Linux), then reaps it. Killing one that was reaped
    /// already is nothing.
    fn kill(&self) {
        let mut child = self.child();
        if !self.reaped.swap(true, Ordering::SeqCst) {
            kill_group(child.id());
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Its exit status when it ended on its own; then it is reaped, and what is left of its group is killed at once.
    fn exited(&self) -> Option<ExitStatus> {
        let mut child = self.child();
        let status = child.try_wait().ok().flatten()?;
        if !self.reaped.swap(true, Ordering::SeqCst) {
            kill_group(child.id());
        }
        Some(status)
    }
}

/// The host's supervisor: the builds it declared, the fences it proved, and the children it runs.
pub struct Supervisor {
    builds: BTreeMap<ContentHash, PinnedBuild>,
    fences: BTreeMap<Name, Fence>,
    running: Mutex<Vec<Weak<Running>>>,
}

impl Supervisor {
    /// A supervisor of these builds behind these fences, and nothing else.
    pub fn new(builds: Vec<PinnedBuild>, fences: Vec<Fence>) -> Supervisor {
        Supervisor {
            builds: builds.into_iter().map(|b| (b.hash, b)).collect(),
            fences: fences.into_iter().map(|f| (f.name.clone(), f)).collect(),
            running: Mutex::new(Vec::new()),
        }
    }

    /// Starts the child `spec` names. Refused, with nothing started: a fence not proved here, a guest behind a fence
    /// that does not confine it, a build not declared, a program whose bytes are not its pin's.
    pub fn start(&self, spec: &ChildSpec) -> Result<ChildLease, Refusal> {
        let fence = self.fences.get(&spec.fence).filter(|f| f.confines() || spec.policy == ChildPolicy::Organ).ok_or_else(|| {
            Refusal::new(FENCE_NOT_PROVED, format!("the fence {} is not proved on this machine for a {:?}", spec.fence, spec.policy))
        })?;
        let build = self.builds.get(&spec.build).ok_or_else(|| Refusal::new(CHILD_BUILD_NOT_DECLARED, format!("this host declared no build {}", spec.build.short())))?;
        let not_started = |why: std::io::Error| Refusal::new(CHILD_NOT_STARTED, format!("the build {} was not started: {why}", build.hash.short()));
        // The bytes hashed are the bytes started: the program is opened once, hashed through that handle, and the
        // process is started from the same handle, so a file changed in between is not what runs.
        let mut program = File::open(&build.program).map_err(not_started)?;
        let mut bytes = Vec::new();
        program.read_to_end(&mut bytes).map_err(not_started)?;
        if ContentHash::of(&bytes) != build.hash {
            return Err(Refusal::new(CHILD_BUILD_NOT_PINNED, format!("the program of the build {} is not the pinned bytes", build.hash.short())));
        }
        drop(bytes);
        let mut command = Command::new(format!("/proc/self/fd/{}", program.as_raw_fd()));
        command.args(&build.args).env_clear().current_dir("/").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).process_group(0);
        if let Some(name) = build.program.file_name() {
            command.arg0(name);
        }
        let ruleset = fence.confine(&mut command, &program).map_err(not_started)?;
        let mut child = command.spawn().map_err(not_started)?;
        drop((program, ruleset));
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        let running = Arc::new(Running { child: Mutex::new(child), grant: spec.grant, revoked: AtomicBool::new(false), reaped: AtomicBool::new(false) });
        let (Some(mut stdin), Some(stdout)) = (stdin, stdout) else {
            running.kill();
            return Err(Refusal::new(CHILD_NOT_STARTED, "the child's pipe was not made"));
        };
        let (to_child, outgoing) = channel::<Vec<u8>>();
        std::thread::spawn(move || {
            for bytes in outgoing {
                if stdin.write_all(&bytes).and_then(|()| stdin.flush()).is_err() {
                    return;
                }
            }
        });
        let (incoming, from_child) = channel();
        let budget = spec.budget.clone();
        let (limit, bound, setting) = (budget.frame_bytes, budget.answer_bytes, budget.setting.clone());
        std::thread::spawn(move || read_answers(stdout, limit, bound, &setting, &incoming));
        let mut live = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        live.retain(|r| r.strong_count() > 0);
        live.push(Arc::downgrade(&running));
        Ok(ChildLease { running, to_child: Some(to_child), from_child, budget, ended: None })
    }

    /// Takes back the Grant `grant` on this host: every child that runs under it is killed and reaped before this
    /// returns, and its lease answers [`CHILD_REVOKED`] from then on. Gives the number of children ended.
    pub fn revoke(&self, grant: &Id) -> usize {
        let live: Vec<Arc<Running>> = self.running.lock().unwrap_or_else(PoisonError::into_inner).iter().filter_map(Weak::upgrade).collect();
        let ended = live.iter().filter(|r| r.grant == *grant && !r.revoked.swap(true, Ordering::SeqCst));
        ended.map(|r| r.kill()).count()
    }
}

/// One child the host runs, held by the caller of [`Supervisor::start`]. Dropping it ends the child.
pub struct ChildLease {
    running: Arc<Running>,
    to_child: Option<Sender<Vec<u8>>>,
    from_child: Receiver<Result<Vec<u8>, Refusal>>,
    budget: ChildBudget,
    ended: Option<Refusal>,
}

impl ChildLease {
    /// One step: `message` is sent to the child in frames, and its one answer is read within the step's time and
    /// bytes. Past either, or on a child that ended or answered no frames, the child is killed and reaped, and this
    /// and every later step answer that refusal.
    pub fn step(&mut self, message: &[u8]) -> Result<Vec<u8>, Refusal> {
        if let Some(ended) = &self.ended {
            return Err(ended.clone());
        }
        let answer = self.exchange(message);
        if let Err(refusal) = &answer {
            self.end(refusal.clone());
        }
        answer
    }

    fn exchange(&mut self, message: &[u8]) -> Result<Vec<u8>, Refusal> {
        // What came before the message was sent: a refusal of the pipe keeps its word; an answer is one not asked.
        let answer = match self.from_child.try_recv() {
            Ok(Ok(_)) => Ok(Err(Refusal::new(CHILD_ENDED, "the child answered a step it was not asked"))),
            Ok(Err(refusal)) => Ok(Err(refusal)),
            Err(_) if self.to_child.as_ref().is_some_and(|to| to.send(frames(message, self.budget.frame_bytes)).is_ok()) => {
                self.from_child.recv_timeout(self.budget.step)
            }
            Err(_) => Err(RecvTimeoutError::Disconnected),
        };
        match answer {
            _ if self.running.revoked.load(Ordering::SeqCst) => Err(revoked()),
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) => Err(Refusal::new(
                CHILD_OUT_OF_BUDGET,
                format!("{}: the step took longer than {} ms", self.budget.setting, self.budget.step.as_millis()),
            )),
            Err(RecvTimeoutError::Disconnected) => Err(Refusal::new(CHILD_ENDED, "the child closed its pipe")),
        }
    }

    /// The child's process id, for the host's own records.
    pub fn process_id(&self) -> u32 {
        self.running.child().id()
    }

    /// Ends the child now: killed and reaped before this returns.
    pub fn cancel(self) {}

    /// Lets the child end on its own: its input is closed, and it has one step's time to exit; past it, it is
    /// killed. Reaped before this returns, with its exit status; [`CHILD_OUT_OF_BUDGET`] when it had to be killed.
    pub fn reap(mut self) -> Result<ExitStatus, Refusal> {
        self.to_child = None;
        let until = Instant::now() + self.budget.step;
        loop {
            if let Some(status) = self.running.exited() {
                self.ended = Some(Refusal::new(CHILD_ENDED, "the child was reaped"));
                return Ok(status);
            }
            if Instant::now() >= until {
                let refusal = Refusal::new(CHILD_OUT_OF_BUDGET, format!("{}: the child did not exit within {} ms", self.budget.setting, self.budget.step.as_millis()));
                self.end(refusal.clone());
                return Err(refusal);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn end(&mut self, refusal: Refusal) {
        self.to_child = None;
        self.running.kill();
        self.ended = Some(refusal);
    }
}

impl Drop for ChildLease {
    fn drop(&mut self) {
        self.to_child = None;
        self.running.kill();
    }
}

fn revoked() -> Refusal {
    Refusal::new(CHILD_REVOKED, "the Grant the child ran under was taken back")
}

/// The reader of a child's pipe: one message after another, until the pipe ends or a message is refused.
fn read_answers(mut out: ChildStdout, limit: u32, bound: u64, setting: &Name, answers: &Sender<Result<Vec<u8>, Refusal>>) {
    loop {
        let answer = read_answer(&mut out, limit, bound, setting);
        let last = answer.is_err();
        if answers.send(answer).is_err() || last {
            return;
        }
    }
}

/// One message from the pipe: a frame over the limit or a flag that is neither 0 nor 1 is refused before its body is
/// read, and an answer over `bound` bytes before the frame that crosses it is read.
fn read_answer(out: &mut impl Read, limit: u32, bound: u64, setting: &Name) -> Result<Vec<u8>, Refusal> {
    let ended = |why: std::io::Error| Refusal::new(CHILD_ENDED, format!("the child's pipe ended: {why}"));
    let (mut framed, mut body) = (Vec::new(), 0u64);
    loop {
        let mut header = [0u8; FRAME_HEADER];
        out.read_exact(&mut header).map_err(ended)?;
        let len = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        if len > limit || header[4] > 1 {
            return read_message(&header, limit).map(|(message, _)| message);
        }
        body += u64::from(len);
        if body > bound {
            return Err(Refusal::new(CHILD_OUT_OF_BUDGET, format!("{setting}: the answer is over {bound} bytes")));
        }
        framed.extend_from_slice(&header);
        let at = framed.len();
        framed.resize(at + len as usize, 0);
        out.read_exact(&mut framed[at..]).map_err(ended)?;
        if header[4] == 0 {
            return read_message(&framed, limit).map(|(message, _)| message);
        }
    }
}
