//! The host's supervisor of the processes it starts (the plan for the blocked packs, "Host starts a process"; needs
//! G32 and G23). One supervisor, two policies: an organ ([`ChildPolicy::Organ`]: a trusted build a declaration pins,
//! G32) and a guest's runner ([`ChildPolicy::Guest`]: code that is not the engine's own, G23).
//!
//! What a child is handed, and nothing else: a sealed copy in memory of the bytes of the build this host declared when
//! the supervisor was made ([`PinnedBuild`]; the copy is hashed against its pin at every start, and the copy is what
//! runs, never the program's path read again), the host's own arguments for it, behind a fence this host proved
//! ([`Fence`]), and one private pipe of frames (`core_pack::organ::frames`): its standard input and output. A call
//! names a build by its pin and a fence by its name; it can NOT name a program, a path, an argument, an environment
//! variable or a network, so a capability reaches a child only as a message the caller writes into the pipe from what
//! the Gate judged. The child inherits no environment, its working folder is `/`, its error output goes nowhere, and
//! every descriptor of the host's but the three of the pipe and the error output is closed at its exec, however it
//! was opened (an allow-list of three, set in the child: a library's descriptor without close-on-exec is closed too).
//!
//! Every request carries a tag of 16 random bytes before its message, and the child's answer must begin with the same
//! tag: an answer to a request it was not asked (written early, or twice) ends the child. The tag only correlates an
//! answer with its request: an answer taken also needs its request written whole within the step. The host reads a child's
//! pipe only while a request waits on its answer, one answer at a time, within the answer's bytes; a frame that
//! carries nothing and is not the last is refused.
//!
//! The deadline of each step and the kill are the host's alone: a step that runs past its time or answers more bytes
//! than its budget ends the child, killed and reaped before the step answers. A lease dropped, cancelled or revoked
//! ([`Supervisor::revoke`]) ends its child the same way: a child never outlives its lease or the Grant it ran under.
//! A Grant taken back stays taken back on this supervisor: a later start under it is refused, and a revoke and a
//! start are one after the other, so no child of it slips past the revoke.
//!
//! A child behind a fence that confines it is bounded for its whole life, not only within a step: its memory and its
//! processes from before its program runs (the budget's `memory_bytes` of address space in each process and
//! `processes` at once: at most their product in all; `descriptors` open in each process), and its processor time by not running its program before its
//! first request (the guest waits at a gate, before its exec, until the host opens it) and by being held stopped
//! between its steps (it runs only while a request waits).
//!
//! What the process fence does NOT do (it is not a sandbox, and a guest is never started behind it): it does not stop
//! the child from opening a file the host's user can open or a network connection, and a process the child started
//! that left the child's process group is not killed with it (the host kills the whole group). A start needs Linux on
//! x86_64 or aarch64 (the sealed copy, the close at the exec, the group kill): elsewhere every start is refused. The
//! Landlock fence of Linux ([`Fence::landlock`]) confines a child: it holds a guest.

use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_pack::organ::{FRAME_HEADER, frames};
use core_pack::words::ORGAN_FRAME;
use core_pack_api::ContentHash;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::PathBuf;
#[cfg(not(target_os = "macos"))]
use std::process::Stdio;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};
use core_pack_api::runner::limit_wait;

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
/// The name of the Landlock fence of Linux with a run's own folder to write in ([`Fence::landlock_run`]).
pub const LANDLOCK_RUN_FENCE: Name = Name::new("host.fence.linux_landlock_run");

/// The bytes of the tag before each request and its answer.
const TAG: usize = 16;
#[cfg(unix)]
const SIGKILL: usize = libc::SIGKILL as usize;
#[cfg(unix)]
const SIGCONT: usize = libc::SIGCONT as usize;
#[cfg(unix)]
const SIGSTOP: usize = libc::SIGSTOP as usize;
#[cfg(not(unix))]
const SIGKILL: usize = 9;
#[cfg(not(unix))]
const SIGCONT: usize = 18;
#[cfg(not(unix))]
const SIGSTOP: usize = 19;

pub mod native;
pub mod seatbelt;

pub use seatbelt::{
    FENCE_UNPROVEN_BADGE, FenceProof, FenceRecord, SEATBELT_FENCE, SEATBELT_RUN_FENCE,
    UnfencedTracking,
};

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod linux;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use linux::{
    Confinement, ProcessHandle, ended_unreaped, enter, landlock_version, process_handle,
    read_sealed, sealed_copy, signal_group, wait_ended,
};
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
struct RunCleanup;

#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "macos")]
use macos::{
    ProcessHandle, RunCleanup, ended_unreaped, landlock_version, read_sealed, sealed_copy,
    signal_group, wait_ended,
};

/// Elsewhere (neither Linux x86_64/aarch64 nor macOS) nothing starts: there is no sealed copy,
/// no close at the exec and no group kill.
#[cfg(not(any(
    all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")),
    target_os = "macos"
)))]
#[cfg_attr(not(unix), allow(dead_code))]
mod elsewhere {
    use std::path::Path;
    use std::{ffi::CString, fs::File, io, path::PathBuf};
    fn unsupported<T>() -> io::Result<T> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub(super) struct RunCleanup;
    pub(super) fn sealed_copy(_: &[u8]) -> io::Result<File> {
        unsupported()
    }
    pub(super) fn read_sealed(_: &mut File) -> io::Result<Vec<u8>> {
        unsupported()
    }
    pub(super) struct Confinement;
    impl Confinement {
        #[allow(clippy::too_many_arguments)]
        pub(super) fn new(
            _: &[PathBuf],
            _: &[PathBuf],
            _: bool,
            _: bool,
            _: Option<&Path>,
            _: &[PathBuf],
            _: i32,
            _: Vec<CString>,
            _: u64,
            _: u32,
            _: u32,
        ) -> io::Result<(Confinement, File)> {
            unsupported()
        }
        pub(super) fn ending_with_starter(self) -> Confinement {
            self
        }
    }
    pub(super) fn enter(_: Option<&Confinement>) -> io::Result<()> {
        unsupported()
    }
    pub(super) fn ended_unreaped(_: u32) -> bool {
        false
    }
    pub(super) fn signal_group(_: u32, _: usize) {}
    pub(super) fn landlock_version() -> Option<u32> {
        None
    }
    pub(super) struct ProcessHandle;
    pub(super) fn process_handle(_: u32) -> Option<ProcessHandle> {
        None
    }
    pub(super) fn wait_ended(_: &ProcessHandle) {}
}
#[cfg(not(any(
    all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")),
    target_os = "macos"
)))]
use elsewhere::{
    Confinement, ProcessHandle, RunCleanup, ended_unreaped, enter, landlock_version,
    process_handle, read_sealed, sealed_copy, signal_group, wait_ended,
};

/// One build this host may start: the program's path on this machine, pinned by the plain hash of its bytes (an
/// organ's `OrganBuild::hash`), and the host's own arguments for it. Declared when the supervisor is made; a call
/// adds no argument and names no path.
#[derive(Clone, Debug)]
pub struct PinnedBuild {
    pub hash: ContentHash,
    pub program: PathBuf,
    pub args: Vec<String>,
}

fn declared_builds(builds: Vec<PinnedBuild>) -> BTreeMap<ContentHash, Option<PinnedBuild>> {
    let mut declared: BTreeMap<ContentHash, Option<PinnedBuild>> = BTreeMap::new();
    for build in builds {
        let entry = declared
            .entry(build.hash)
            .or_insert_with(|| Some(build.clone()));
        if entry
            .as_ref()
            .is_some_and(|known| (&known.program, &known.args) != (&build.program, &build.args))
        {
            *entry = None;
        }
    }
    declared
}

/// A fence this host proved it puts around a child. The only fences are the ones made here, so a fence that was not
/// proved on this machine cannot be handed to a supervisor.
#[derive(Clone, Debug)]
pub struct Fence {
    name: Name,
    /// The folders a child may read and run programs from, for a fence that confines it; `None` for one that does
    /// not. Only a fence that confines a child may hold a guest.
    readable: Option<Vec<PathBuf>>,
    /// The one folder a child behind it may write beneath (a run's own folder, [`Fence::landlock_run`]); none for
    /// every other fence.
    writable: Vec<PathBuf>,
    /// Widened by the Owner's admitted set (row fence-carries-real-done-command): the wide system-call filter (files
    /// made, renamed and removed beneath the writable folders, sockets of the local family) and the null devices.
    wide: bool,
    /// The Owner admitted sockets of the local family too.
    sockets: bool,
    /// The scratch folder the Owner admitted as the run's own /tmp (one of `writable`).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    tmp: Option<PathBuf>,
    /// THE SEAT'S CARRIAGE (row seat-sandbox-green-behind-fence): single files bound alone into the private root at
    /// their own paths, a regular file read and run (the program that speaks at the door), a socket connected to (the
    /// seats' side of the door); nothing beside them in their folders is seen.
    files: Vec<PathBuf>,
    /// The child's error output goes where this program's goes ([`Fence::heard`]), not to nowhere.
    heard: bool,
    /// Whether this fence was proved active on this machine or carries an unproven-fence badge.
    proof: FenceProof,
    /// Reason recorded on [`FenceRecord`] when `proof == FenceProof::Unproven`.
    unproven_reason: Option<String>,
    /// Optional override path for macOS `sandbox-exec` (defaults to `/usr/bin/sandbox-exec`).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    sandbox_exec: Option<PathBuf>,
}

impl Fence {
    fn base(
        name: Name,
        readable: Option<Vec<PathBuf>>,
        writable: Vec<PathBuf>,
        wide: bool,
        sockets: bool,
        tmp: Option<PathBuf>,
        files: Vec<PathBuf>,
    ) -> Fence {
        Fence {
            name,
            readable,
            writable,
            wide,
            sockets,
            tmp,
            files,
            heard: false,
            proof: FenceProof::Proved,
            unproven_reason: None,
            sandbox_exec: None,
        }
    }

    /// This fence, its child's error output going where this program's own goes: the guest of a kept job's run copies
    /// there what the command prints as it prints it (row a-residents-long-command-runs-as-a-kept-job-its-end-wakes-it).
    pub(crate) fn heard(self) -> Fence {
        Fence { heard: true, ..self }
    }

    fn errors(&self) -> std::process::Stdio {
        if self.heard {
            std::process::Stdio::inherit()
        } else {
            std::process::Stdio::null()
        }
    }

    /// The process fence: a process of its own, in a process group of its own, with no environment, the working
    /// folder `/`, standard error to nowhere, and none of the host's handles. It confines nothing (the module's
    /// doc says what it does not do), so it holds an organ and never a guest.
    pub fn process() -> Fence {
        Fence::base(PROCESS_FENCE, None, Vec::new(), false, false, None, Vec::new())
    }

    /// The Landlock fence of Linux, when it is proved on this machine.
    pub fn landlock(probe: &PinnedBuild, readable: Vec<PathBuf>) -> Option<Fence> {
        Fence::proved(
            probe,
            Fence::base(
                LANDLOCK_FENCE,
                Some(readable),
                Vec::new(),
                false,
                false,
                None,
                Vec::new(),
            ),
        )
    }

    /// The Landlock fence with one run's own folder (the sandbox runner's, `crate::sandbox_run`).
    pub fn landlock_run(probe: &PinnedBuild, readable: Vec<PathBuf>, run: PathBuf) -> Option<Fence> {
        Fence::proved(
            probe,
            Fence::base(
                LANDLOCK_RUN_FENCE,
                Some(readable),
                vec![run],
                false,
                false,
                None,
                Vec::new(),
            ),
        )
    }

    /// The Landlock run fence widened by the Owner's admitted set.
    pub fn landlock_run_admitting(
        probe: &PinnedBuild,
        readable: Vec<PathBuf>,
        run: PathBuf,
        writes: Vec<PathBuf>,
        sockets: bool,
        tmp: Option<PathBuf>,
    ) -> Option<Fence> {
        let writable = std::iter::once(run).chain(writes).chain(tmp.clone()).collect();
        Fence::proved(
            probe,
            Fence::base(
                LANDLOCK_RUN_FENCE,
                Some(readable),
                writable,
                true,
                sockets,
                tmp,
                Vec::new(),
            ),
        )
    }

    /// The run fence of a SEAT's run with its carriage.
    pub fn landlock_run_carrying(
        probe: &PinnedBuild,
        readable: Vec<PathBuf>,
        run: PathBuf,
        writes: Vec<PathBuf>,
        files: Vec<PathBuf>,
        tmp: Option<PathBuf>,
    ) -> Option<Fence> {
        let writable = std::iter::once(run).chain(writes).chain(tmp.clone()).collect();
        Fence::proved(
            probe,
            Fence::base(
                LANDLOCK_RUN_FENCE,
                Some(readable),
                writable,
                true,
                true,
                tmp,
                files,
            ),
        )
    }

    /// The macOS Seatbelt fence (`sandbox-exec`), when proved on this machine; `None` off macOS
    /// or when Seatbelt cannot be proved.
    pub fn seatbelt(probe: &PinnedBuild, readable: Vec<PathBuf>) -> Option<Fence> {
        let _ = probe;
        Fence::prove_seatbelt_fence(
            std::path::Path::new(seatbelt::DEFAULT_SANDBOX_EXEC),
            Fence::base(
                SEATBELT_FENCE,
                Some(readable),
                Vec::new(),
                false,
                false,
                None,
                Vec::new(),
            ),
        )
        .ok()
    }

    /// The macOS Seatbelt fence with a run's writable folder, when proved on this machine.
    pub fn seatbelt_run(probe: &PinnedBuild, readable: Vec<PathBuf>, run: PathBuf) -> Option<Fence> {
        let _ = probe;
        Fence::prove_seatbelt_fence(
            std::path::Path::new(seatbelt::DEFAULT_SANDBOX_EXEC),
            Fence::base(
                SEATBELT_RUN_FENCE,
                Some(readable),
                vec![run],
                false,
                false,
                None,
                Vec::new(),
            ),
        )
        .ok()
    }

    /// The macOS Seatbelt fence admitting extra reads, writes, scratch, and local Unix sockets.
    pub fn seatbelt_run_admitting(
        probe: &PinnedBuild,
        readable: Vec<PathBuf>,
        run: PathBuf,
        writes: Vec<PathBuf>,
        sockets: bool,
        tmp: Option<PathBuf>,
    ) -> Option<Fence> {
        let _ = probe;
        let writable = std::iter::once(run).chain(writes).chain(tmp.clone()).collect();
        Fence::prove_seatbelt_fence(
            std::path::Path::new(seatbelt::DEFAULT_SANDBOX_EXEC),
            Fence::base(
                SEATBELT_RUN_FENCE,
                Some(readable),
                writable,
                true,
                sockets,
                tmp,
                Vec::new(),
            ),
        )
        .ok()
    }

    /// The macOS Seatbelt fence for a seat's run with its carriage.
    pub fn seatbelt_run_carrying(
        probe: &PinnedBuild,
        readable: Vec<PathBuf>,
        run: PathBuf,
        writes: Vec<PathBuf>,
        files: Vec<PathBuf>,
        tmp: Option<PathBuf>,
    ) -> Option<Fence> {
        let _ = probe;
        let writable = std::iter::once(run).chain(writes).chain(tmp.clone()).collect();
        Fence::prove_seatbelt_fence(
            std::path::Path::new(seatbelt::DEFAULT_SANDBOX_EXEC),
            Fence::base(
                SEATBELT_RUN_FENCE,
                Some(readable),
                writable,
                true,
                true,
                tmp,
                files,
            ),
        )
        .ok()
    }

    /// The macOS Seatbelt fence that NEVER refuses a start when Seatbelt cannot be proved
    /// (`oneiron-arch-0066-self-healing-v1.md:196`): proceeds with [`FenceProof::Unproven`] and
    /// records [`FENCE_UNPROVEN_BADGE`] on the run record.
    pub fn seatbelt_or_unproven(probe: &PinnedBuild, readable: Vec<PathBuf>) -> Fence {
        let _ = probe;
        Fence::seatbelt_or_unproven_with(
            std::path::Path::new(seatbelt::DEFAULT_SANDBOX_EXEC),
            Fence::base(
                SEATBELT_FENCE,
                Some(readable),
                Vec::new(),
                false,
                false,
                None,
                Vec::new(),
            ),
        )
    }

    /// [`Fence::seatbelt_run`] that proceeds with a visible [`FENCE_UNPROVEN_BADGE`] when
    /// Seatbelt cannot be proved on the host.
    pub fn seatbelt_run_or_unproven(
        probe: &PinnedBuild,
        readable: Vec<PathBuf>,
        run: PathBuf,
    ) -> Fence {
        Fence::seatbelt_run_with_sandbox_exec_or_unproven(
            std::path::Path::new(seatbelt::DEFAULT_SANDBOX_EXEC),
            probe,
            readable,
            run,
        )
    }

    /// [`Fence::seatbelt_run_or_unproven`] using an explicit `sandbox_exec` launcher path (used by
    /// tests to exercise the unproven-fence badge deterministically without touching system paths).
    pub fn seatbelt_run_with_sandbox_exec_or_unproven(
        sandbox_exec: &std::path::Path,
        probe: &PinnedBuild,
        readable: Vec<PathBuf>,
        run: PathBuf,
    ) -> Fence {
        let _ = probe;
        Fence::seatbelt_or_unproven_with(
            sandbox_exec,
            Fence::base(
                SEATBELT_RUN_FENCE,
                Some(readable),
                vec![run],
                false,
                false,
                None,
                Vec::new(),
            ),
        )
    }

    /// [`Fence::seatbelt_run_admitting`] that proceeds with [`FENCE_UNPROVEN_BADGE`] when
    /// Seatbelt cannot be proved.
    pub fn seatbelt_run_admitting_or_unproven(
        probe: &PinnedBuild,
        readable: Vec<PathBuf>,
        run: PathBuf,
        writes: Vec<PathBuf>,
        sockets: bool,
        tmp: Option<PathBuf>,
    ) -> Fence {
        Fence::seatbelt_run_admitting_with_sandbox_exec_or_unproven(
            std::path::Path::new(seatbelt::DEFAULT_SANDBOX_EXEC),
            probe,
            readable,
            run,
            writes,
            sockets,
            tmp,
        )
    }

    /// [`Fence::seatbelt_run_admitting_or_unproven`] using an explicit `sandbox_exec` launcher.
    pub fn seatbelt_run_admitting_with_sandbox_exec_or_unproven(
        sandbox_exec: &std::path::Path,
        probe: &PinnedBuild,
        readable: Vec<PathBuf>,
        run: PathBuf,
        writes: Vec<PathBuf>,
        sockets: bool,
        tmp: Option<PathBuf>,
    ) -> Fence {
        let _ = probe;
        let writable = std::iter::once(run).chain(writes).chain(tmp.clone()).collect();
        Fence::seatbelt_or_unproven_with(
            sandbox_exec,
            Fence::base(
                SEATBELT_RUN_FENCE,
                Some(readable),
                writable,
                true,
                sockets,
                tmp,
                Vec::new(),
            ),
        )
    }

    /// [`Fence::seatbelt_run_carrying`] that proceeds with [`FENCE_UNPROVEN_BADGE`] when
    /// Seatbelt cannot be proved.
    pub fn seatbelt_run_carrying_or_unproven(
        probe: &PinnedBuild,
        readable: Vec<PathBuf>,
        run: PathBuf,
        writes: Vec<PathBuf>,
        files: Vec<PathBuf>,
        tmp: Option<PathBuf>,
    ) -> Fence {
        let _ = probe;
        let writable = std::iter::once(run).chain(writes).chain(tmp.clone()).collect();
        Fence::seatbelt_or_unproven_with(
            std::path::Path::new(seatbelt::DEFAULT_SANDBOX_EXEC),
            Fence::base(
                SEATBELT_RUN_FENCE,
                Some(readable),
                writable,
                true,
                true,
                tmp,
                files,
            ),
        )
    }

    fn seatbelt_or_unproven_with(sandbox_exec: &std::path::Path, fence: Fence) -> Fence {
        match Fence::prove_seatbelt_fence(sandbox_exec, fence.clone()) {
            Ok(proved) => proved,
            Err(why) => Fence {
                proof: FenceProof::Unproven,
                unproven_reason: Some(why),
                sandbox_exec: Some(sandbox_exec.to_path_buf()),
                ..fence
            },
        }
    }

    #[cfg(target_os = "macos")]
    fn prove_seatbelt_fence(
        sandbox_exec: &std::path::Path,
        mut fence: Fence,
    ) -> Result<Fence, String> {
        let readable = fence.readable.as_deref().unwrap_or(&[]);
        macos::prove_seatbelt(
            sandbox_exec,
            readable,
            &fence.writable,
            &fence.files,
            fence.wide,
            fence.sockets,
        )?;
        fence.proof = FenceProof::Proved;
        fence.unproven_reason = None;
        fence.sandbox_exec = Some(sandbox_exec.to_path_buf());
        Ok(fence)
    }

    #[cfg(not(target_os = "macos"))]
    fn prove_seatbelt_fence(
        _sandbox_exec: &std::path::Path,
        _fence: Fence,
    ) -> Result<Fence, String> {
        Err("macOS Seatbelt is not available on this operating system".into())
    }

    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    fn proved(probe: &PinnedBuild, fence: Fence) -> Option<Fence> {
        let name = fence.name.clone();
        let supervisor = Supervisor::new(vec![probe.clone()], vec![fence.clone()]);
        let budget = ChildBudget {
            step: Duration::from_secs(5),
            answer_bytes: 0,
            frame_bytes: 1,
            memory_bytes: 1 << 30,
            processes: 1,
            descriptors: 64,
            setting: LANDLOCK_FENCE,
        };
        let grant = Id::of(core_base::fingerprint::Purpose::new("host.fence_proof"), &[]);
        let spec = ChildSpec {
            policy: ChildPolicy::Guest,
            build: probe.hash,
            fence: name,
            grant,
            budget,
        };
        let lease = supervisor.start(&spec).ok()?;
        let read = |pid: &str, what: &str| std::fs::read_link(format!("/proc/{pid}/ns/{what}")).ok();
        let pid = lease.guest_id()?.to_string();
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        let holds = |field: [&str; 2]| status.lines().any(|line| line.split_whitespace().eq(field));
        let own = |what: &str| read(&pid, what).is_some_and(|ns| Some(ns) != read("self", what));
        (holds(["NoNewPrivs:", "1"])
            && holds(["Seccomp:", "2"])
            && own("net")
            && own("mnt")
            && own("pid"))
        .then_some(fence)
    }

    #[cfg(not(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )))]
    fn proved(_probe: &PinnedBuild, _fence: Fence) -> Option<Fence> {
        None
    }

    /// The version of Landlock this machine's kernel gives (`None`: none).
    pub fn landlock_version() -> Option<u32> {
        landlock_version()
    }

    pub fn name(&self) -> &Name {
        &self.name
    }

    /// Whether it keeps a child from what the host's user may reach (or is a macOS Seatbelt fence
    /// carrying a visible unproven badge): only such a fence holds a guest.
    pub fn confines(&self) -> bool {
        self.readable.is_some()
    }

    /// Whether the platform fence was proved active on this machine.
    pub fn is_proved(&self) -> bool {
        self.proof == FenceProof::Proved
    }

    /// Visible record of the fence posture (including [`FENCE_UNPROVEN_BADGE`] when unproven).
    pub fn record(&self) -> FenceRecord {
        match self.proof {
            FenceProof::Proved => FenceRecord::proved(self.name.clone()),
            FenceProof::Unproven => FenceRecord::unproven(
                self.name.clone(),
                self.unproven_reason
                    .clone()
                    .unwrap_or_else(|| "platform fence could not be proved".into()),
            ),
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn sandbox_exec_path(&self) -> &std::path::Path {
        self.sandbox_exec
            .as_deref()
            .unwrap_or_else(|| std::path::Path::new(seatbelt::DEFAULT_SANDBOX_EXEC))
    }
}

/// The command that starts `build` from its sealed copy `copy` behind `fence`: no environment, the folder `/`, the
/// pipe, error output to nowhere, a process group of its own, and the fence's steps between its fork and its exec
/// (behind every fence the close of the host's descriptors at the exec; behind one that confines, the steps of its
/// confinement, which run the sealed copy with the build's arguments themselves); behind one that confines, also the
/// gate of its guest, which the host opens at the first request.
#[cfg(target_os = "macos")]
fn command(
    build: &PinnedBuild,
    copy: macos::SealedCopy,
    fence: &Fence,
    budget: &ChildBudget,
    policy: ChildPolicy,
) -> std::io::Result<(Command, Option<std::fs::File>, RunCleanup, macos::MacSpawnPlan)> {
    macos::build_command(build, copy, fence, budget, policy)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn command(
    build: &PinnedBuild,
    copy: &std::fs::File,
    fence: &Fence,
    budget: &ChildBudget,
    policy: ChildPolicy,
) -> std::io::Result<(Command, Option<std::fs::File>, RunCleanup)> {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::process::CommandExt;
    let mut command = Command::new(format!("/proc/self/fd/{}", copy.as_raw_fd()));
    command
        .args(&build.args)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(fence.errors())
        .process_group(0);
    let name = build.program.file_name().unwrap_or(build.program.as_os_str());
    command.arg0(name);
    let (confinement, gate) = match &fence.readable {
        Some(readable) => {
            let args =
                std::iter::once(name.as_bytes()).chain(build.args.iter().map(|a| a.as_bytes()));
            let args = args
                .map(|a| std::ffi::CString::new(a).map_err(std::io::Error::other))
                .collect::<std::io::Result<_>>()?;
            let (confinement, gate) = Confinement::new(
                readable,
                &fence.writable,
                fence.wide,
                fence.sockets,
                fence.tmp.as_deref(),
                &fence.files,
                copy.as_raw_fd(),
                args,
                budget.memory_bytes,
                budget.processes,
                budget.descriptors,
            )?;
            // a guest does not outlive the thread that started it (row hole-run-beside-red-on-head)
            let confinement = if policy.is_guest() {
                confinement.ending_with_starter()
            } else {
                confinement
            };
            (Some(confinement), Some(gate))
        }
        None => (None, None),
    };
    #[allow(unsafe_code)] // the steps run in the child between its fork and its exec
    // SAFETY: `enter` makes system calls only, on what was made before the fork: it allocates nothing and takes no
    // lock.
    unsafe {
        command.pre_exec(move || enter(confinement.as_ref()));
    }
    Ok((command, gate, RunCleanup))
}

/// Off Unix no process is started (a start is refused before it reaches here: there is no sealed copy).
#[cfg(not(unix))]
fn command(
    _: &PinnedBuild,
    _: &std::fs::File,
    _: &Fence,
    _: &ChildBudget,
    _: ChildPolicy,
) -> std::io::Result<(Command, Option<std::fs::File>, RunCleanup)> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Which policy a child runs under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildPolicy {
    /// A trusted build a declaration pins (an organ, G32): behind any fence this host proved.
    Organ,
    /// The runner of code that is not the engine's own (G23): only behind a proved fence that confines it.
    Guest,
    /// A guest on an unproven macOS fence opting into `sandbox.unproven_fence.disclaim_responsibility`:
    /// starts disclaimed via runtime `dlsym` and adds responsible-process tracking beside the public
    /// tracker. On proved fences or non-macOS hosts this behaves identically to [`Self::Guest`].
    GuestDisclaimed,
}

impl ChildPolicy {
    /// Guest policy with opt-in `sandbox.unproven_fence.disclaim_responsibility` (default `false`).
    pub const fn guest(disclaim_responsibility: bool) -> Self {
        if disclaim_responsibility {
            Self::GuestDisclaimed
        } else {
            Self::Guest
        }
    }

    pub const fn is_guest(self) -> bool {
        matches!(self, Self::Guest | Self::GuestDisclaimed)
    }

    pub const fn disclaims_responsibility(self) -> bool {
        matches!(self, Self::GuestDisclaimed)
    }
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
    /// Behind a fence that confines it: how many bytes of address space each process of the child may hold, from
    /// its start until it is reaped.
    pub memory_bytes: u64,
    /// Behind a fence that confines it: how many processes the child may run at once, itself among them.
    pub processes: u32,
    /// Behind a fence that confines it: how many descriptors each process of the child may hold open at once (its
    /// descriptors' numbers stay below it), so its pipes hold no more of the kernel's memory than that.
    pub descriptors: u32,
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

/// The one process of a lease, shared with the supervisor so that a revoke can end it. Dropping the last hold of it
/// ends it, so a start that fails after the spawn leaves no process.
struct Running {
    child: Mutex<Child>,
    grant: Id,
    /// Whether it is held stopped while no request waits (behind a fence that confines it).
    held: bool,
    /// The gate of a held child's guest, until it is opened: its program runs only once one byte is written here.
    gate: Mutex<Option<std::fs::File>>,
    /// A held child's guest (the child forked it and waits on it): its process id and a handle on it.
    guest: Option<(u32, ProcessHandle)>,
    revoked: AtomicBool,
    /// Whether the child was reaped: from then on its number is not its own, and its group is killed no more.
    reaped: AtomicBool,
    /// Platform cleanup guard (keeps macOS sealed executable dir alive until the child ends).
    _cleanup: RunCleanup,
}

impl Running {
    fn child(&self) -> MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Kills every process of its group and then it, while it is not reaped (so the group's number is still its),
    /// then reaps it. Killing one that was reaped already is nothing.
    fn kill(&self) {
        let mut child = self.child();
        if !self.reaped.swap(true, Ordering::SeqCst) {
            signal_group(child.id(), SIGKILL);
            let _ = child.kill();
            let _ = child.wait();
            // The guest died with its group; it is ended (and its namespace with it) before this returns.
            if let Some((_, guest)) = &self.guest {
                wait_ended(guest);
            }
        }
    }

    /// Its exit status when it ended on its own. It is seen ended without being reaped, what is left of its group is
    /// killed while the number is still its, and then it is reaped.
    fn exited(&self) -> Option<ExitStatus> {
        let mut child = self.child();
        if self.reaped.load(Ordering::SeqCst) {
            return child.try_wait().ok().flatten();
        }
        if !ended_unreaped(child.id()) {
            return None;
        }
        signal_group(child.id(), SIGKILL);
        self.reaped.store(true, Ordering::SeqCst);
        child.wait().ok()
    }
}

impl Running {
    /// Opens the gate of a held child's guest, once: its program runs from then on, as its steps let it.
    fn open_gate(&self) {
        if let Some(mut gate) = self.gate.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = gate.write_all(&[1]);
        }
    }

    /// Lets the processes of a held child run (`true`) or stops them all (`false`), while it is not reaped. A child
    /// that is not held runs on.
    fn hold(&self, run: bool) {
        let child = self.child();
        if self.held && !self.reaped.load(Ordering::SeqCst) {
            signal_group(child.id(), if run { SIGCONT } else { SIGSTOP });
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.kill();
    }
}

/// The Grants taken back on this supervisor and the children it runs, under one lock: a revoke and a start are one
/// after the other.
#[derive(Default)]
struct Children {
    revoked: BTreeSet<Id>,
    running: Vec<Weak<Running>>,
}

/// The host's supervisor: the builds it declared, the fences it proved, and the children it runs.
pub struct Supervisor {
    /// The builds by pin; `None` for a pin declared twice with another program path or other arguments, which starts
    /// nothing (one pin with two meanings).
    builds: BTreeMap<ContentHash, Option<PinnedBuild>>,
    fences: BTreeMap<Name, Fence>,
    children: Mutex<Children>,
}

impl Supervisor {
    /// A supervisor of these builds behind these fences, and nothing else. Two builds of one pin that differ in
    /// their program path or their arguments are one pin with two meanings: a start of it is refused.
    pub fn new(builds: Vec<PinnedBuild>, fences: Vec<Fence>) -> Supervisor {
        Supervisor {
            builds: declared_builds(builds),
            fences: fences.into_iter().map(|f| (f.name.clone(), f)).collect(),
            children: Mutex::new(Children::default()),
        }
    }

    /// Whether this supervisor declared the build `build` under one meaning, so that a start may name it.
    pub fn has_build(&self, build: ContentHash) -> bool {
        self.builds.get(&build).is_some_and(Option::is_some)
    }

    /// Starts the child `spec` names. Refused, with nothing started: a fence not proved here, a guest behind a fence
    /// that does not confine it, a build not declared, a program whose bytes are not its pin's, a Grant taken back.
    pub fn start(&self, spec: &ChildSpec) -> Result<ChildLease, Refusal> {
        let fence = self.fences.get(&spec.fence).filter(|f| f.confines() || spec.policy == ChildPolicy::Organ).ok_or_else(|| {
            Refusal::new(FENCE_NOT_PROVED, format!("the fence {} is not proved on this machine for a {:?}", spec.fence, spec.policy))
        })?;
        let declared = self.builds.get(&spec.build).ok_or_else(|| Refusal::new(CHILD_BUILD_NOT_DECLARED, format!("this host declared no build {}", spec.build.short())))?;
        let build = declared.as_ref().ok_or_else(|| {
            Refusal::new(CHILD_BUILD_NOT_DECLARED, format!("this host declared the pin {} twice, with other programs or arguments", spec.build.short()))
        })?;
        let not_started = |why: std::io::Error| Refusal::new(CHILD_NOT_STARTED, format!("the build {} was not started: {why}", build.hash.short()));
        // The bytes hashed are the bytes started: the program is read once into a sealed copy in memory, the sealed
        // copy is hashed, and the process is started from it. Nothing can change it once it is sealed.
        let mut copy = sealed_copy(&std::fs::read(&build.program).map_err(not_started)?).map_err(not_started)?;
        if ContentHash::of(&read_sealed(&mut copy).map_err(not_started)?) != build.hash {
            return Err(Refusal::new(CHILD_BUILD_NOT_PINNED, format!("the program of the build {} is not the pinned bytes", build.hash.short())));
        }
        #[cfg(target_os = "macos")]
        let mut fence_record = fence.record();
        #[cfg(not(target_os = "macos"))]
        let fence_record = fence.record();
        #[cfg(target_os = "macos")]
        let (mut command, gate, cleanup, spawn_plan) =
            command(build, copy, fence, &spec.budget, spec.policy).map_err(not_started)?;
        #[cfg(not(target_os = "macos"))]
        let (mut command, gate, cleanup) =
            command(build, &copy, fence, &spec.budget, spec.policy).map_err(not_started)?;
        let mut children = self.children.lock().unwrap_or_else(PoisonError::into_inner);
        if children.revoked.contains(&spec.grant) {
            return Err(revoked());
        }
        let mut child = command.spawn().map_err(not_started)?;
        #[cfg(not(target_os = "macos"))]
        drop(copy);
        drop(command);
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        let held = fence.confines();
        // A held child's guest waits at its gate, its program not run, until its first request: it is alive, so the
        // number the child's record gives is its own.
        let gate = Mutex::new(gate);
        let pid = child.id();
        #[cfg(target_os = "macos")]
        let guest = {
            let (attached, tracking) = macos::attach_guest(pid, held, spawn_plan);
            if let Some(tracking) = tracking {
                fence_record = fence_record.with_tracking(tracking);
            }
            attached
        };
        #[cfg(not(target_os = "macos"))]
        let guest = {
            let record = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))
                .unwrap_or_default();
            record
                .split_whitespace()
                .next()
                .and_then(|g| g.parse().ok())
                .and_then(|g| Some((g, process_handle(g)?)))
                .filter(|_| held)
        };
        let found = guest.is_some() || !held;
        let running = Arc::new(Running {
            child: Mutex::new(child),
            grant: spec.grant,
            held,
            gate,
            guest,
            revoked: AtomicBool::new(false),
            reaped: AtomicBool::new(false),
            _cleanup: cleanup,
        });
        if !found {
            return Err(Refusal::new(
                CHILD_NOT_STARTED,
                "the guest behind the fence was not found waiting at its gate",
            ));
        }
        children.running.retain(|r| r.strong_count() > 0);
        children.running.push(Arc::downgrade(&running));
        drop(children);
        let (Some(stdin), Some(stdout)) = (stdin, stdout) else {
            return Err(Refusal::new(CHILD_NOT_STARTED, "the child's pipe was not made"));
        };
        let pipe = Pipe::start(stdin, stdout, &spec.budget).map_err(not_started)?;
        Ok(ChildLease {
            running,
            pipe: Some(pipe),
            budget: spec.budget.clone(),
            fence_record,
            ended: None,
        })
    }

    /// Takes back the Grant `grant` on this supervisor: every child that runs under it is killed and reaped before
    /// this returns, a second revoke of the same Grant on another thread included (it waits on the kills the first
    /// began), its lease answers [`CHILD_REVOKED`] from then on, and a start under it is refused. Gives the number of
    /// children this revoke took back, so each child is counted once.
    pub fn revoke(&self, grant: &Id) -> usize {
        let live: Vec<(Arc<Running>, bool)> = {
            let mut children = self.children.lock().unwrap_or_else(PoisonError::into_inner);
            children.revoked.insert(*grant);
            let live = children.running.iter().filter_map(Weak::upgrade).filter(|r| r.grant == *grant);
            live.map(|r| {
                let first = !r.revoked.swap(true, Ordering::SeqCst);
                (r, first)
            })
            .collect()
        };
        live.iter().filter(|(running, first)| {
            running.kill();
            *first
        })
        .count()
    }
}

/// The host's [`core_pack::OrganRunner`] for one judged call (J5): it starts the organ's build behind the fence
/// `fence` under the Grant and the budget the Gate judged, and holds the lease it got, so the organ runs on after the
/// start until the caller takes the lease ([`OrganStarter::lease`]) or drops this. It can NOT start a build the host
/// did not declare, run behind a fence the host did not prove, or outlive a revoke of its Grant.
pub struct OrganStarter<'a> {
    supervisor: &'a Supervisor,
    fence: Name,
    grant: Id,
    budget: ChildBudget,
    lease: Mutex<Option<ChildLease>>,
}

impl<'a> OrganStarter<'a> {
    pub fn new(supervisor: &'a Supervisor, fence: Name, grant: Id, budget: ChildBudget) -> OrganStarter<'a> {
        OrganStarter { supervisor, fence, grant, budget, lease: Mutex::new(None) }
    }

    /// The lease of the organ it started; `None` when none started.
    pub fn lease(self) -> Option<ChildLease> {
        self.lease.into_inner().unwrap_or_else(PoisonError::into_inner)
    }
}

impl core_pack::OrganRunner for OrganStarter<'_> {
    /// Starts `build` (named by its pin) as an organ; a second start ends the organ of the first.
    fn start(&self, build: &core_pack::OrganBuild) -> Result<(), Refusal> {
        let (fence, budget) = (self.fence.clone(), self.budget.clone());
        let lease = self.supervisor.start(&ChildSpec { policy: ChildPolicy::Organ, build: build.hash, fence, grant: self.grant, budget })?;
        *self.lease.lock().unwrap_or_else(PoisonError::into_inner) = Some(lease);
        Ok(())
    }
}

/// The two threads of a child's pipe: the writer of its requests, and the reader of the one answer a request waits
/// on (it reads nothing while none waits).
struct Pipe {
    requests: SyncSender<Vec<u8>>,
    /// Whether each request was written whole, one word per request.
    written: Receiver<bool>,
    awaited: SyncSender<[u8; TAG]>,
    answers: Receiver<Result<Vec<u8>, Refusal>>,
}

impl Pipe {
    fn start(mut stdin: ChildStdin, mut stdout: ChildStdout, budget: &ChildBudget) -> std::io::Result<Pipe> {
        let (requests, outgoing) = sync_channel::<Vec<u8>>(1);
        let (whole, written) = sync_channel::<bool>(1);
        let (awaited, tags) = sync_channel::<[u8; TAG]>(1);
        let (incoming, answers) = sync_channel(1);
        let (limit, bound, setting) = (budget.frame_bytes, budget.answer_bytes.saturating_add(TAG as u64), budget.setting.clone());
        std::thread::Builder::new().name("host-node child writer".into()).spawn(move || {
            for bytes in outgoing {
                let sent = stdin.write_all(&bytes).and_then(|()| stdin.flush()).is_ok();
                if whole.send(sent).is_err() || !sent {
                    return;
                }
            }
        })?;
        std::thread::Builder::new().name("host-node child reader".into()).spawn(move || {
            for tag in tags {
                let answer = read_answer(&mut stdout, limit, bound, &setting).and_then(|mut answer| {
                    if !answer.starts_with(&tag) {
                        return Err(Refusal::new(CHILD_ENDED, "the child answered a request it was not asked"));
                    }
                    answer.drain(..TAG);
                    Ok(answer)
                });
                let last = answer.is_err();
                if incoming.send(answer).is_err() || last {
                    return;
                }
            }
        })?;
        Ok(Pipe { requests, written, awaited, answers })
    }
}

/// One child the host runs, held by the caller of [`Supervisor::start`]. Dropping it ends the child.
pub struct ChildLease {
    running: Arc<Running>,
    pipe: Option<Pipe>,
    budget: ChildBudget,
    fence_record: FenceRecord,
    ended: Option<Refusal>,
}

impl ChildLease {
    /// One step: `message` is sent to the child in frames, after a tag of its own, and its one answer, which begins
    /// with that tag, is read within the step's time and bytes; the request must also be written whole within that
    /// time (the tag correlates the answer with its request; it does not prove the child read the request). Past
    /// either, on a child that ended, answered no frames, answered another tag or answered before its request was
    /// written whole, or under a Grant taken back, the child is killed and reaped, and this and every later step
    /// answer that refusal.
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
        let revoked_now = || self.running.revoked.load(Ordering::SeqCst);
        if revoked_now() {
            return Err(revoked());
        }
        let began = Instant::now();
        let mut tag = [0u8; TAG];
        getrandom::getrandom(&mut tag).map_err(|why| Refusal::new(CHILD_ENDED, format!("no random tag for the request: {why}")))?;
        let request = frames(&[&tag[..], message].concat(), self.budget.frame_bytes);
        self.running.open_gate();
        self.running.hold(true);
        let sent = self.pipe.as_ref().is_some_and(|pipe| pipe.awaited.send(tag).is_ok() && pipe.requests.send(request).is_ok());
        let answer = match &self.pipe {
            Some(pipe) if sent => pipe.answers.recv_timeout(limit_wait(self.budget.step)),
            _ => Err(RecvTimeoutError::Disconnected),
        };
        let whole = match (&self.pipe, &answer) {
            (Some(pipe), Ok(Ok(_))) => {
                let left = self.budget.step.saturating_sub(began.elapsed());
                pipe.written.recv_timeout(limit_wait(left)) == Ok(true)
            }
            _ => true,
        };
        self.running.hold(false);
        match answer {
            _ if revoked_now() => Err(revoked()),
            Ok(Ok(_)) if !whole => Err(Refusal::new(CHILD_ENDED, "the child answered a request that was not written whole within the step")),
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) => Err(Refusal::new(
                CHILD_OUT_OF_BUDGET,
                format!("{}: the step took longer than {} ms", self.budget.setting, self.budget.step.as_millis()),
            )),
            Err(RecvTimeoutError::Disconnected) => Err(Refusal::new(CHILD_ENDED, "the child closed its pipe")),
        }
    }

    /// The child's process id, for the host's own records: the leader of its process group. Behind a fence that
    /// confines it, that is the host's process that waits on the guest ([`ChildLease::guest_id`]).
    pub fn process_id(&self) -> u32 {
        self.running.child().id()
    }

    /// Behind a fence that confines it, the process id of the guest (the first process of its own process-id
    /// namespace), as this host numbers it; `None` behind one that does not.
    pub fn guest_id(&self) -> Option<u32> {
        self.running.guest.as_ref().map(|(pid, _)| *pid)
    }

    /// Visible record of the fence posture this child runs under (including
    /// [`FENCE_UNPROVEN_BADGE`] when a macOS fence could not be proved).
    pub fn fence_record(&self) -> &FenceRecord {
        &self.fence_record
    }

    /// Ends the child now: killed and reaped before this returns.
    pub fn cancel(self) {}

    /// Lets the child end on its own: its input is closed, and it has one step's time to exit; past it, it is
    /// killed. Reaped before this returns, with its exit status; [`CHILD_OUT_OF_BUDGET`] when it had to be killed.
    pub fn reap(mut self) -> Result<ExitStatus, Refusal> {
        #[cfg(target_os = "macos")]
        if let Some((_, guest)) = &self.running.guest {
            macos::sweep_before_exit(guest);
        }
        self.pipe = None;
        // A guest whose gate was never opened ends at its gate, its program not run.
        drop(self.running.gate.lock().unwrap_or_else(PoisonError::into_inner).take());
        self.running.hold(true);
        let until = Instant::now() + limit_wait(self.budget.step);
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
        self.pipe = None;
        self.running.kill();
        self.ended = Some(refusal);
    }
}

impl Drop for ChildLease {
    fn drop(&mut self) {
        self.pipe = None;
        self.running.kill();
    }
}

fn revoked() -> Refusal {
    Refusal::new(CHILD_REVOKED, "the Grant the child ran under was taken back")
}

/// One answer from the pipe, put together as its frames come: a frame over the limit, a flag that is neither 0 nor
/// 1, or a frame that carries nothing and is not the last is refused before more is read (the codec's word), and an
/// answer over `bound` bytes before the frame that crosses it is read. It holds at most `bound` bytes.
fn read_answer(out: &mut impl Read, limit: u32, bound: u64, setting: &Name) -> Result<Vec<u8>, Refusal> {
    let ended = |why: std::io::Error| Refusal::new(CHILD_ENDED, format!("the child's pipe ended: {why}"));
    let mut answer = Vec::new();
    loop {
        let mut header = [0u8; FRAME_HEADER];
        out.read_exact(&mut header).map_err(ended)?;
        let (len, more) = (u32::from_le_bytes([header[0], header[1], header[2], header[3]]), header[4]);
        if len > limit || more > 1 || (more == 1 && len == 0) {
            let why = format!("a frame of {len} bytes with the flag {more} (limit {limit}; a frame that is not the last carries bytes)");
            return Err(Refusal::new(ORGAN_FRAME, why));
        }
        if answer.len() as u64 + u64::from(len) > bound {
            return Err(Refusal::new(CHILD_OUT_OF_BUDGET, format!("{setting}: the answer is over {} bytes", bound.saturating_sub(TAG as u64))));
        }
        let at = answer.len();
        answer.resize(at + len as usize, 0);
        out.read_exact(&mut answer[at..]).map_err(ended)?;
        if more == 0 {
            return Ok(answer);
        }
    }
}
