//! Fenced Linux native child lease for Codec v1 inference workers.
//!
//! Launches a pinned native executable from a sealed in-memory copy behind Linux
//! [`Fence::landlock_run_admitting`] (`sockets: true`) with a private `0700` run directory,
//! strict config JSON, read-only sealed model descriptor on fd 0, stdout line handshake
//! (`observe` identity JSON / `serve` `ready`), peer-authenticated `AF_UNIX` stream, and framed
//! Codec v1 / `SCM_RIGHTS` exchange.
//!
//! Off Linux (`x86_64` / `aarch64`), every native lease launch is refused with
//! [`FENCE_NOT_PROVED`].

#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
use super::FENCE_NOT_PROVED;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use super::FENCE_NOT_PROVED;
use super::{
    CHILD_BUILD_NOT_DECLARED, CHILD_BUILD_NOT_PINNED, CHILD_ENDED, CHILD_NOT_STARTED,
    CHILD_OUT_OF_BUDGET, ChildBudget, PinnedBuild, SIGKILL, revoked,
};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_pack_api::ContentHash;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use core_pack_api::runner::limit_wait;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use std::ffi::OsStr;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use std::io::Write;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use std::os::fd::AsRawFd;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use std::process::Child;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use std::time::Instant;

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod linux;

/// The sole input region encoding admitted for keepsake native launches.
pub const INPUT_ENCODING_TEXT_JSON: &str = "text_json";
/// Codec v1 frame length prefix size in bytes (8-byte big-endian unsigned integer).
pub const FRAME_HEADER_BYTES: usize = 8;
/// Hard upper bound on a single Codec v1 frame payload in bytes (64 MiB).
pub const MAX_FRAME_PAYLOAD_BYTES: u64 = 64 * 1024 * 1024;

/// Complete 8-key identity pins verified by the native worker before binding in `serve` mode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativePins {
    pub model: String,
    pub tokenizer: String,
    pub template: String,
    pub runtime: String,
    pub features: String,
    pub backend: String,
    pub library_version: String,
    pub kernel_sha256: String,
}

/// Parameters for launching a confined native worker in `observe` or `serve` mode.
#[derive(Clone, Debug)]
pub struct NativeLaunchSpec {
    pub build: ContentHash,
    pub grant: Id,
    pub budget: ChildBudget,
    pub pages: u32,
    pub input_encoding: String,
    pub run_root: Option<PathBuf>,
}

#[derive(Serialize)]
struct ObserveConfig<'a> {
    pages: u32,
    input_encoding: &'a str,
    model_fd: u32,
}

#[derive(Serialize)]
struct ServeConfig<'a> {
    pages: u32,
    input_encoding: &'a str,
    model_fd: u32,
    pins: &'a NativePins,
}

fn validate_spec(spec: &NativeLaunchSpec) -> Result<(), Refusal> {
    if spec.pages == 0 {
        return Err(Refusal::new(
            CHILD_NOT_STARTED,
            "native child launch requires pages > 0",
        ));
    }
    if spec.input_encoding != INPUT_ENCODING_TEXT_JSON {
        return Err(Refusal::new(
            CHILD_NOT_STARTED,
            format!(
                "native child launch requires input_encoding {INPUT_ENCODING_TEXT_JSON}, got {}",
                spec.input_encoding
            ),
        ));
    }
    Ok(())
}

fn encode_frame_header(
    payload_len: usize,
    setting: &Name,
) -> Result<[u8; FRAME_HEADER_BYTES], Refusal> {
    let len = u64::try_from(payload_len).unwrap_or(u64::MAX);
    if len > MAX_FRAME_PAYLOAD_BYTES {
        return Err(Refusal::new(
            CHILD_OUT_OF_BUDGET,
            format!(
                "{setting}: native frame payload length {len} exceeds {MAX_FRAME_PAYLOAD_BYTES}"
            ),
        ));
    }
    Ok(len.to_be_bytes())
}

fn validate_frame_length(len: u64, answer_bytes: u64, setting: &Name) -> Result<usize, Refusal> {
    if len > MAX_FRAME_PAYLOAD_BYTES {
        return Err(Refusal::new(
            CHILD_ENDED,
            format!("malformed native frame length {len} exceeds {MAX_FRAME_PAYLOAD_BYTES}"),
        ));
    }
    if len > answer_bytes {
        return Err(Refusal::new(
            CHILD_OUT_OF_BUDGET,
            format!("{setting}: native frame length {len} exceeds budget {answer_bytes}"),
        ));
    }
    usize::try_from(len).map_err(|_| {
        Refusal::new(
            CHILD_ENDED,
            format!("malformed native frame length {len} does not fit usize"),
        )
    })
}

fn strip_single_line(mut bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    }
    if bytes.is_empty() || bytes.contains(&b'\n') {
        return None;
    }
    Some(bytes)
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
struct RunDirGuard {
    path: Option<PathBuf>,
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
impl RunDirGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn path(&self) -> &Path {
        self.path.as_deref().expect("run dir guard still armed")
    }

    fn disarm(&mut self) -> PathBuf {
        self.path.take().expect("run dir guard already disarmed")
    }
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
impl Drop for RunDirGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
struct NativeRunning {
    child: Mutex<Child>,
    grant: Id,
    gate: Mutex<Option<std::fs::File>>,
    guest: (u32, linux::NativeProcessHandle),
    run_dir: PathBuf,
    config_path: PathBuf,
    socket_path: Option<PathBuf>,
    revoked: AtomicBool,
    reaped: AtomicBool,
    cleaned: Mutex<bool>,
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
impl NativeRunning {
    fn child(&self) -> std::sync::MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_revoked(&self) -> bool {
        self.revoked.load(Ordering::SeqCst)
    }

    fn open_gate(&self) {
        if let Some(mut gate) = self
            .gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = gate.write_all(&[1]);
        }
    }

    fn close_gate(&self) {
        drop(
            self.gate
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        );
    }

    fn cleanup_files(&self) {
        let mut cleaned = self.cleaned.lock().unwrap_or_else(PoisonError::into_inner);
        if !*cleaned {
            if let Some(socket) = &self.socket_path {
                let _ = std::fs::remove_file(socket);
            }
            let _ = std::fs::remove_file(&self.config_path);
            let _ = std::fs::remove_dir_all(&self.run_dir);
            *cleaned = true;
        }
    }

    fn wait_guest_reaped(&self) {
        linux::wait_guest_ended(&self.guest.1);
        // A pidfd signals readability as soon as the guest enters EXIT_ZOMBIE, before init or a
        // subreaper finishes reaping the reparented grandchild. Wait briefly while `/proc/<pid>`
        // still reports a zombie/dead task so callers observe the child tree fully reaped.
        let stat_path = format!("/proc/{}/stat", self.guest.0);
        let deadline = Instant::now() + Duration::from_secs(2);
        while let Ok(stat) = std::fs::read_to_string(&stat_path) {
            let state = stat
                .rsplit_once(") ")
                .and_then(|(_, rest)| rest.bytes().next());
            if !matches!(state, Some(b'Z' | b'X' | b'x')) || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn kill_and_cleanup(&self) {
        self.close_gate();
        {
            let mut child = self.child();
            if !self.reaped.swap(true, Ordering::SeqCst) {
                linux::kill_group(child.id(), SIGKILL);
                let _ = child.kill();
                let _ = child.wait();
                self.wait_guest_reaped();
            }
        }
        self.cleanup_files();
    }

    fn exited(&self) -> Option<ExitStatus> {
        let mut child = self.child();
        if self.reaped.load(Ordering::SeqCst) {
            return child.try_wait().ok().flatten();
        }
        if !linux::child_ended_unreaped(child.id()) {
            return None;
        }
        linux::kill_group(child.id(), SIGKILL);
        self.reaped.store(true, Ordering::SeqCst);
        let status = child.wait().ok();
        self.wait_guest_reaped();
        status
    }

    fn still_alive(&self) -> bool {
        let child = self.child();
        !self.reaped.load(Ordering::SeqCst) && !linux::child_ended_unreaped(child.id())
    }
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
impl Drop for NativeRunning {
    fn drop(&mut self) {
        self.kill_and_cleanup();
    }
}

#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
struct NativeRunning {
    grant: Id,
    revoked: AtomicBool,
}

#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
impl NativeRunning {
    fn kill_and_cleanup(&self) {}
}

#[derive(Default)]
struct NativeChildren {
    revoked: BTreeSet<Id>,
    running: Vec<Weak<NativeRunning>>,
}

/// Supervisor for confined native child launches (`observe` and `serve`).
pub struct NativeSupervisor {
    builds: BTreeMap<ContentHash, Option<PinnedBuild>>,
    children: Mutex<NativeChildren>,
}

impl NativeSupervisor {
    /// Creates a supervisor admitting only the declared pinned builds.
    ///
    /// Declaring the same build hash twice with differing program paths or arguments marks that
    /// hash conflicting so every launch of it is refused with [`CHILD_BUILD_NOT_DECLARED`].
    pub fn new(builds: Vec<PinnedBuild>) -> NativeSupervisor {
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
        NativeSupervisor {
            builds: declared,
            children: Mutex::new(NativeChildren::default()),
        }
    }

    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    fn lookup_build(&self, hash: ContentHash) -> Result<&PinnedBuild, Refusal> {
        let declared = self.builds.get(&hash).ok_or_else(|| {
            Refusal::new(
                CHILD_BUILD_NOT_DECLARED,
                format!("this host declared no native build {}", hash.short()),
            )
        })?;
        declared.as_ref().ok_or_else(|| {
            Refusal::new(
                CHILD_BUILD_NOT_DECLARED,
                format!(
                    "this host declared native pin {} twice with conflicting program or arguments",
                    hash.short()
                ),
            )
        })
    }

    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    fn seal_and_verify(&self, build: &PinnedBuild) -> Result<std::fs::File, Refusal> {
        let not_started = |why: std::io::Error| {
            Refusal::new(
                CHILD_NOT_STARTED,
                format!(
                    "native build {} could not be read or sealed: {why}",
                    build.hash.short()
                ),
            )
        };
        let bytes = std::fs::read(&build.program).map_err(not_started)?;
        let mut copy = linux::seal_executable(&bytes).map_err(not_started)?;
        let verified = linux::read_sealed_executable(&mut copy).map_err(not_started)?;
        if ContentHash::of(&verified) != build.hash {
            return Err(Refusal::new(
                CHILD_BUILD_NOT_PINNED,
                format!(
                    "sealed program bytes of native build {} do not match declared pin",
                    build.hash.short()
                ),
            ));
        }
        Ok(copy)
    }

    /// Runs `<program> observe <config>` behind the proved Linux Landlock fence with `model_bytes`
    /// inherited strictly read-only on fd 0, returning the worker's single-line JSON output bytes.
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    pub fn observe(&self, spec: &NativeLaunchSpec, model_bytes: &[u8]) -> Result<Vec<u8>, Refusal> {
        validate_spec(spec)?;
        let build = self.lookup_build(spec.build)?;
        let copy = self.seal_and_verify(build)?;

        let not_started = |why: std::io::Error| {
            Refusal::new(
                CHILD_NOT_STARTED,
                format!("native observe launch failed: {why}"),
            )
        };
        let mut dir_guard = RunDirGuard::new(
            linux::create_private_run_dir(spec.run_root.as_deref()).map_err(not_started)?,
        );
        let config_json = serde_json::to_vec(&ObserveConfig {
            pages: spec.pages,
            input_encoding: &spec.input_encoding,
            model_fd: 0,
        })
        .map_err(|why| {
            Refusal::new(
                CHILD_NOT_STARTED,
                format!("could not serialize observe config: {why}"),
            )
        })?;
        let config_path =
            linux::write_strict_config(dir_guard.path(), &config_json).map_err(not_started)?;
        let fence = linux::prove_fence(build, dir_guard.path()).ok_or_else(|| {
            Refusal::new(
                FENCE_NOT_PROVED,
                "Linux Landlock run fence with local sockets is not proved on this machine",
            )
        })?;
        let model_fd = linux::SealedReadOnlyFd::from_bytes(model_bytes).map_err(not_started)?;
        let mode_args = [OsStr::new("observe"), config_path.as_os_str()];
        let (mut command, gate) =
            linux::build_confined_command(build, &copy, &fence, &spec.budget, &mode_args, model_fd)
                .map_err(not_started)?;

        let (running, stdout) = {
            let mut children = self.children.lock().unwrap_or_else(PoisonError::into_inner);
            if children.revoked.contains(&spec.grant) {
                return Err(revoked());
            }
            let mut child = command.spawn().map_err(not_started)?;
            drop((copy, command));
            let stdout = child.stdout.take();
            let pid = child.id();
            let guest = linux::find_guest(pid);
            let Some(guest) = guest else {
                drop(gate);
                linux::kill_group(pid, SIGKILL);
                let _ = child.kill();
                let _ = child.wait();
                return Err(Refusal::new(
                    CHILD_NOT_STARTED,
                    "confined native observe child was not found waiting at its start gate",
                ));
            };
            let run_dir = dir_guard.disarm();
            let running = Arc::new(NativeRunning {
                child: Mutex::new(child),
                grant: spec.grant,
                gate: Mutex::new(Some(gate)),
                guest,
                run_dir,
                config_path,
                socket_path: None,
                revoked: AtomicBool::new(false),
                reaped: AtomicBool::new(false),
                cleaned: Mutex::new(false),
            });
            let Some(stdout) = stdout else {
                running.kill_and_cleanup();
                return Err(Refusal::new(
                    CHILD_NOT_STARTED,
                    "native observe child stdout pipe was not created",
                ));
            };
            children.running.retain(|r| r.strong_count() > 0);
            children.running.push(Arc::downgrade(&running));
            (running, stdout)
        };

        let deadline = Instant::now() + limit_wait(spec.budget.step);
        running.open_gate();

        let raw = linux::read_stdout(
            stdout.as_raw_fd(),
            false,
            spec.budget.answer_bytes,
            deadline,
            || running.is_revoked(),
        );
        drop(stdout);

        let raw = match raw {
            Ok(bytes) => {
                if running.is_revoked() {
                    running.kill_and_cleanup();
                    return Err(revoked());
                }
                bytes
            }
            Err(err) => {
                running.kill_and_cleanup();
                if running.is_revoked() || matches!(err, linux::IoError::Revoked) {
                    return Err(revoked());
                }
                return Err(match err {
                    linux::IoError::Revoked => revoked(),
                    linux::IoError::Timeout => Refusal::new(
                        CHILD_OUT_OF_BUDGET,
                        format!(
                            "{}: native observe exceeded {} ms",
                            spec.budget.setting,
                            spec.budget.step.as_millis()
                        ),
                    ),
                    linux::IoError::TooLarge => Refusal::new(
                        CHILD_OUT_OF_BUDGET,
                        format!(
                            "{}: native observe output exceeded {} bytes",
                            spec.budget.setting, spec.budget.answer_bytes
                        ),
                    ),
                    linux::IoError::Eof | linux::IoError::ControlTruncated => Refusal::new(
                        CHILD_ENDED,
                        "native observe child closed stdout unexpectedly",
                    ),
                    linux::IoError::Os(why) => Refusal::new(
                        CHILD_ENDED,
                        format!("native observe stdout read failed: {why}"),
                    ),
                });
            }
        };

        let status = loop {
            if running.is_revoked() {
                running.kill_and_cleanup();
                return Err(revoked());
            }
            let exited = running.exited();
            if running.is_revoked() {
                running.kill_and_cleanup();
                return Err(revoked());
            }
            if let Some(status) = exited {
                break status;
            }
            if Instant::now() >= deadline {
                running.kill_and_cleanup();
                if running.is_revoked() {
                    return Err(revoked());
                }
                return Err(Refusal::new(
                    CHILD_OUT_OF_BUDGET,
                    format!(
                        "{}: native observe did not exit within {} ms",
                        spec.budget.setting,
                        spec.budget.step.as_millis()
                    ),
                ));
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        running.cleanup_files();

        if running.is_revoked() {
            running.kill_and_cleanup();
            return Err(revoked());
        }
        if !status.success() {
            if running.is_revoked() {
                running.kill_and_cleanup();
                return Err(revoked());
            }
            return Err(Refusal::new(
                CHILD_ENDED,
                format!("native observe child exited with status {status}"),
            ));
        }
        let Some(line) = strip_single_line(raw) else {
            if running.is_revoked() {
                running.kill_and_cleanup();
                return Err(revoked());
            }
            return Err(Refusal::new(
                CHILD_ENDED,
                "native observe child did not produce a single-line JSON identity",
            ));
        };
        if line.len() as u64 > spec.budget.answer_bytes {
            if running.is_revoked() {
                running.kill_and_cleanup();
                return Err(revoked());
            }
            return Err(Refusal::new(
                CHILD_OUT_OF_BUDGET,
                format!(
                    "{}: native observe output exceeded {} bytes",
                    spec.budget.setting, spec.budget.answer_bytes
                ),
            ));
        }
        if running.is_revoked() {
            running.kill_and_cleanup();
            return Err(revoked());
        }
        Ok(line)
    }

    /// Runs `<program> serve <config> <socket>` behind the proved Linux Landlock fence with
    /// `model_bytes` inherited strictly read-only on fd 0, waits for the exact line `ready`,
    /// verifies socket permissions/ownership and `SO_PEERCRED`, and returns the active lease.
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    pub fn serve(
        &self,
        spec: &NativeLaunchSpec,
        pins: &NativePins,
        model_bytes: &[u8],
    ) -> Result<NativeChildLease, Refusal> {
        validate_spec(spec)?;
        let build = self.lookup_build(spec.build)?;
        let copy = self.seal_and_verify(build)?;

        let not_started = |why: std::io::Error| {
            Refusal::new(
                CHILD_NOT_STARTED,
                format!("native serve launch failed: {why}"),
            )
        };
        let mut dir_guard = RunDirGuard::new(
            linux::create_private_run_dir(spec.run_root.as_deref()).map_err(not_started)?,
        );
        let socket_path = linux::socket_path_for(dir_guard.path()).map_err(not_started)?;
        let config_json = serde_json::to_vec(&ServeConfig {
            pages: spec.pages,
            input_encoding: &spec.input_encoding,
            model_fd: 0,
            pins,
        })
        .map_err(|why| {
            Refusal::new(
                CHILD_NOT_STARTED,
                format!("could not serialize serve config: {why}"),
            )
        })?;
        let config_path =
            linux::write_strict_config(dir_guard.path(), &config_json).map_err(not_started)?;
        let fence = linux::prove_fence(build, dir_guard.path()).ok_or_else(|| {
            Refusal::new(
                FENCE_NOT_PROVED,
                "Linux Landlock run fence with local sockets is not proved on this machine",
            )
        })?;
        let model_fd = linux::SealedReadOnlyFd::from_bytes(model_bytes).map_err(not_started)?;
        let mode_args = [
            OsStr::new("serve"),
            config_path.as_os_str(),
            socket_path.as_os_str(),
        ];
        let (mut command, gate) =
            linux::build_confined_command(build, &copy, &fence, &spec.budget, &mode_args, model_fd)
                .map_err(not_started)?;

        let (running, stdout, run_dir) = {
            let mut children = self.children.lock().unwrap_or_else(PoisonError::into_inner);
            if children.revoked.contains(&spec.grant) {
                return Err(revoked());
            }
            let mut child = command.spawn().map_err(not_started)?;
            drop((copy, command));
            let stdout = child.stdout.take();
            let pid = child.id();
            let guest = linux::find_guest(pid);
            let Some(guest) = guest else {
                drop(gate);
                linux::kill_group(pid, SIGKILL);
                let _ = child.kill();
                let _ = child.wait();
                return Err(Refusal::new(
                    CHILD_NOT_STARTED,
                    "confined native serve child was not found waiting at its start gate",
                ));
            };
            let run_dir = dir_guard.disarm();
            let running = Arc::new(NativeRunning {
                child: Mutex::new(child),
                grant: spec.grant,
                gate: Mutex::new(Some(gate)),
                guest,
                run_dir: run_dir.clone(),
                config_path,
                socket_path: Some(socket_path.clone()),
                revoked: AtomicBool::new(false),
                reaped: AtomicBool::new(false),
                cleaned: Mutex::new(false),
            });
            let Some(stdout) = stdout else {
                running.kill_and_cleanup();
                return Err(Refusal::new(
                    CHILD_NOT_STARTED,
                    "native serve child stdout pipe was not created",
                ));
            };
            children.running.retain(|r| r.strong_count() > 0);
            children.running.push(Arc::downgrade(&running));
            (running, stdout, run_dir)
        };

        let deadline = Instant::now() + limit_wait(spec.budget.step);
        running.open_gate();

        let ready_raw = linux::read_stdout(
            stdout.as_raw_fd(),
            true,
            spec.budget.answer_bytes,
            deadline,
            || running.is_revoked(),
        );
        drop(stdout);

        let ready_raw = match ready_raw {
            Ok(bytes) => {
                if running.is_revoked() {
                    running.kill_and_cleanup();
                    return Err(revoked());
                }
                bytes
            }
            Err(err) => {
                running.kill_and_cleanup();
                if running.is_revoked() || matches!(err, linux::IoError::Revoked) {
                    return Err(revoked());
                }
                return Err(match err {
                    linux::IoError::Revoked => revoked(),
                    linux::IoError::Timeout => Refusal::new(
                        CHILD_OUT_OF_BUDGET,
                        format!(
                            "{}: native child did not signal ready within {} ms",
                            spec.budget.setting,
                            spec.budget.step.as_millis()
                        ),
                    ),
                    linux::IoError::TooLarge => Refusal::new(
                        CHILD_OUT_OF_BUDGET,
                        format!(
                            "{}: native ready line exceeded {} bytes",
                            spec.budget.setting, spec.budget.answer_bytes
                        ),
                    ),
                    linux::IoError::Eof | linux::IoError::ControlTruncated => Refusal::new(
                        CHILD_NOT_STARTED,
                        "native child closed stdout before printing ready",
                    ),
                    linux::IoError::Os(why) => Refusal::new(
                        CHILD_NOT_STARTED,
                        format!("reading native child ready line failed: {why}"),
                    ),
                });
            }
        };

        if running.is_revoked() {
            running.kill_and_cleanup();
            return Err(revoked());
        }
        if !ready_raw.ends_with(b"\n") {
            running.kill_and_cleanup();
            if running.is_revoked() {
                return Err(revoked());
            }
            return Err(Refusal::new(
                CHILD_NOT_STARTED,
                "native child exited before printing ready",
            ));
        }
        let line = &ready_raw[..ready_raw.len() - 1];
        if line.len() as u64 > spec.budget.answer_bytes {
            running.kill_and_cleanup();
            if running.is_revoked() {
                return Err(revoked());
            }
            return Err(Refusal::new(
                CHILD_OUT_OF_BUDGET,
                format!(
                    "{}: native ready line exceeded {} bytes",
                    spec.budget.setting, spec.budget.answer_bytes
                ),
            ));
        }
        if line != b"ready" {
            running.kill_and_cleanup();
            if running.is_revoked() {
                return Err(revoked());
            }
            return Err(Refusal::new(
                CHILD_NOT_STARTED,
                "native child stdout did not match exact ready line",
            ));
        }
        if running.is_revoked() {
            running.kill_and_cleanup();
            return Err(revoked());
        }

        let guest_pid = running.guest.0;
        let stream =
            match linux::verify_socket_and_connect(&run_dir, &socket_path, guest_pid, || {
                !running.is_revoked() && running.still_alive()
            }) {
                Ok(stream) => stream,
                Err(why) => {
                    running.kill_and_cleanup();
                    if running.is_revoked() {
                        return Err(revoked());
                    }
                    return Err(Refusal::new(CHILD_NOT_STARTED, why));
                }
            };

        if running.is_revoked() {
            drop(stream);
            running.kill_and_cleanup();
            return Err(revoked());
        }

        Ok(NativeChildLease {
            running,
            stream: Some(stream),
            budget: spec.budget.clone(),
            run_dir,
            socket_path,
            ended: None,
        })
    }

    #[cfg(not(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )))]
    pub fn observe(
        &self,
        _spec: &NativeLaunchSpec,
        _model_bytes: &[u8],
    ) -> Result<Vec<u8>, Refusal> {
        let _ = &self.builds;
        Err(Refusal::new(
            FENCE_NOT_PROVED,
            "native child confinement is only supported on Linux x86_64/aarch64",
        ))
    }

    #[cfg(not(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )))]
    pub fn serve(
        &self,
        _spec: &NativeLaunchSpec,
        _pins: &NativePins,
        _model_bytes: &[u8],
    ) -> Result<NativeChildLease, Refusal> {
        let _ = &self.builds;
        Err(Refusal::new(
            FENCE_NOT_PROVED,
            "native child confinement is only supported on Linux x86_64/aarch64",
        ))
    }

    /// Revokes `grant`: kills and reaps every live native child under `grant`, removes its run
    /// directory/config/socket, refuses future launches under `grant`, and returns the count of
    /// live children revoked (each counted once).
    pub fn revoke(&self, grant: &Id) -> usize {
        let live: Vec<(Arc<NativeRunning>, bool)> = {
            let mut children = self.children.lock().unwrap_or_else(PoisonError::into_inner);
            children.revoked.insert(*grant);
            let live = children
                .running
                .iter()
                .filter_map(Weak::upgrade)
                .filter(|r| r.grant == *grant);
            live.map(|r| {
                let first = !r.revoked.swap(true, Ordering::SeqCst);
                (r, first)
            })
            .collect()
        };
        live.iter()
            .filter(|(running, first)| {
                running.kill_and_cleanup();
                *first
            })
            .count()
    }
}

/// Active lease on a confined `serve` native worker and its private `AF_UNIX` channel.
///
/// Mutable borrows (`&mut self`) enforce a single writer and sequential frame exchange; `cancel`,
/// `reap`, error, grant revocation, and `Drop` all close the channel, kill and reap the child
/// process tree, and remove the config file, socket, and private `0700` run directory.
pub struct NativeChildLease {
    running: Arc<NativeRunning>,
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    stream: Option<UnixStream>,
    budget: ChildBudget,
    run_dir: PathBuf,
    socket_path: PathBuf,
    ended: Option<Refusal>,
}

impl NativeChildLease {
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    fn fail(&mut self, refusal: Refusal) -> Refusal {
        self.stream = None;
        self.running.kill_and_cleanup();
        let refusal = if self.running.is_revoked() {
            revoked()
        } else {
            refusal
        };
        self.ended = Some(refusal.clone());
        refusal
    }

    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    fn check_open(&mut self) -> Result<(), Refusal> {
        if self.running.is_revoked() {
            return Err(self.fail(revoked()));
        }
        if self.ended.is_some() {
            return Err(Refusal::new(
                CHILD_ENDED,
                "the native child lease has already ended",
            ));
        }
        Ok(())
    }

    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    fn map_io_err(&mut self, err: linux::IoError, context: &str, timeout: Duration) -> Refusal {
        if self.running.is_revoked() {
            return self.fail(revoked());
        }
        let refusal = match err {
            linux::IoError::Revoked => revoked(),
            linux::IoError::Timeout => Refusal::new(
                CHILD_OUT_OF_BUDGET,
                format!(
                    "{}: native {context} exceeded {} ms",
                    self.budget.setting,
                    timeout.as_millis()
                ),
            ),
            linux::IoError::TooLarge => Refusal::new(
                CHILD_OUT_OF_BUDGET,
                format!(
                    "{}: native {context} exceeded {} bytes",
                    self.budget.setting, self.budget.answer_bytes
                ),
            ),
            linux::IoError::ControlTruncated => Refusal::new(
                CHILD_ENDED,
                format!("native {context} encountered truncated control message"),
            ),
            linux::IoError::Eof => Refusal::new(
                CHILD_ENDED,
                format!("native child closed socket during {context}"),
            ),
            linux::IoError::Os(why) => {
                Refusal::new(CHILD_ENDED, format!("native {context} failed: {why}"))
            }
        };
        self.fail(refusal)
    }

    /// Sends one Codec v1 frame (`[u64 BE length][payload]`) over the authenticated `AF_UNIX`
    /// stream.
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    pub fn send_frame(&mut self, payload: &[u8]) -> Result<(), Refusal> {
        self.check_open()?;
        let header = match encode_frame_header(payload.len(), &self.budget.setting) {
            Ok(header) => header,
            Err(refusal) => {
                return Err(self.fail(if self.running.is_revoked() {
                    revoked()
                } else {
                    refusal
                }));
            }
        };
        let Some(fd) = self.stream.as_ref().map(AsRawFd::as_raw_fd) else {
            return Err(self.fail(if self.running.is_revoked() {
                revoked()
            } else {
                Refusal::new(CHILD_ENDED, "native child socket is closed")
            }));
        };
        let timeout = limit_wait(self.budget.step);
        let deadline = Instant::now() + timeout;
        let running = Arc::clone(&self.running);
        linux::send_frame_io(fd, &header, payload, None, deadline, || {
            running.is_revoked()
        })
        .map_err(|err| self.map_io_err(err, "send_frame", timeout))?;
        if self.running.is_revoked() {
            return Err(self.fail(revoked()));
        }
        Ok(())
    }

    /// Sends one Codec v1 frame carrying a sealed read-only Linux memfd of exact `region_bytes`
    /// via `SCM_RIGHTS` attached to the first non-empty frame byte write.
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    pub fn send_frame_with_region(
        &mut self,
        payload: &[u8],
        region_bytes: &[u8],
    ) -> Result<(), Refusal> {
        self.check_open()?;
        let header = match encode_frame_header(payload.len(), &self.budget.setting) {
            Ok(header) => header,
            Err(refusal) => {
                return Err(self.fail(if self.running.is_revoked() {
                    revoked()
                } else {
                    refusal
                }));
            }
        };
        let region_fd = linux::SealedReadOnlyFd::from_bytes(region_bytes).map_err(|why| {
            let refusal = if self.running.is_revoked() {
                revoked()
            } else {
                Refusal::new(
                    CHILD_ENDED,
                    format!("could not create sealed read-only region memfd: {why}"),
                )
            };
            self.fail(refusal)
        })?;
        let Some(fd) = self.stream.as_ref().map(AsRawFd::as_raw_fd) else {
            return Err(self.fail(if self.running.is_revoked() {
                revoked()
            } else {
                Refusal::new(CHILD_ENDED, "native child socket is closed")
            }));
        };
        let timeout = limit_wait(self.budget.step);
        let deadline = Instant::now() + timeout;
        let running = Arc::clone(&self.running);
        linux::send_frame_io(fd, &header, payload, Some(&region_fd), deadline, || {
            running.is_revoked()
        })
        .map_err(|err| self.map_io_err(err, "send_frame_with_region", timeout))?;
        if self.running.is_revoked() {
            return Err(self.fail(revoked()));
        }
        Ok(())
    }

    /// Receives one Codec v1 frame payload directly (no second JSON codec) within `timeout`,
    /// closing any unexpected peer descriptors received via `SCM_RIGHTS`.
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    pub fn recv_frame(&mut self, timeout: Duration) -> Result<Vec<u8>, Refusal> {
        self.check_open()?;
        let Some(fd) = self.stream.as_ref().map(AsRawFd::as_raw_fd) else {
            return Err(self.fail(if self.running.is_revoked() {
                revoked()
            } else {
                Refusal::new(CHILD_ENDED, "native child socket is closed")
            }));
        };
        let wait = limit_wait(timeout);
        let deadline = Instant::now() + wait;
        let running = Arc::clone(&self.running);
        let mut header = [0u8; FRAME_HEADER_BYTES];
        linux::recv_exact_io(fd, &mut header, deadline, || running.is_revoked())
            .map_err(|err| self.map_io_err(err, "recv_frame", wait))?;
        let len = u64::from_be_bytes(header);
        let payload_len =
            match validate_frame_length(len, self.budget.answer_bytes, &self.budget.setting) {
                Ok(n) => n,
                Err(refusal) => {
                    return Err(self.fail(if self.running.is_revoked() {
                        revoked()
                    } else {
                        refusal
                    }));
                }
            };
        if self.running.is_revoked() {
            return Err(self.fail(revoked()));
        }
        let mut payload = vec![0u8; payload_len];
        linux::recv_exact_io(fd, &mut payload, deadline, || running.is_revoked())
            .map_err(|err| self.map_io_err(err, "recv_frame", wait))?;
        if self.running.is_revoked() {
            return Err(self.fail(revoked()));
        }
        Ok(payload)
    }

    #[cfg(not(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )))]
    pub fn send_frame(&mut self, _payload: &[u8]) -> Result<(), Refusal> {
        let _ = (&self.budget, &self.ended);
        Err(Refusal::new(FENCE_NOT_PROVED, "unsupported platform"))
    }

    #[cfg(not(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )))]
    pub fn send_frame_with_region(
        &mut self,
        _payload: &[u8],
        _region_bytes: &[u8],
    ) -> Result<(), Refusal> {
        Err(Refusal::new(FENCE_NOT_PROVED, "unsupported platform"))
    }

    #[cfg(not(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )))]
    pub fn recv_frame(&mut self, _timeout: Duration) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(FENCE_NOT_PROVED, "unsupported platform"))
    }

    /// Host process ID of the supervised child (process-group leader / watcher).
    pub fn process_id(&self) -> u32 {
        #[cfg(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ))]
        {
            self.running.child().id()
        }
        #[cfg(not(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )))]
        {
            0
        }
    }

    /// Host-namespace process ID of the confined guest (PID 1 in its private PID namespace).
    pub fn guest_id(&self) -> Option<u32> {
        #[cfg(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ))]
        {
            Some(self.running.guest.0)
        }
        #[cfg(not(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )))]
        {
            None
        }
    }

    /// Private `0700` run directory holding the child's config JSON and socket.
    pub fn run_dir(&self) -> &Path {
        &self.run_dir
    }

    /// Path of the child's `0600` `AF_UNIX` socket inside [`Self::run_dir`].
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// Immediately closes the channel, kills and reaps the child tree, and removes all run files.
    pub fn cancel(self) {}

    /// Closes the channel and waits up to `budget.step` for the child to exit cleanly, reaping it
    /// and removing all run files. Kills and returns [`CHILD_OUT_OF_BUDGET`] if it does not exit
    /// in time.
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    pub fn reap(mut self) -> Result<ExitStatus, Refusal> {
        self.stream = None;
        self.running.close_gate();
        if self.running.is_revoked() {
            self.running.kill_and_cleanup();
            return Err(self.fail(revoked()));
        }
        if self.ended.is_some() {
            self.running.kill_and_cleanup();
            if self.running.is_revoked() {
                return Err(self.fail(revoked()));
            }
            return Err(Refusal::new(
                CHILD_ENDED,
                "the native child lease has already ended",
            ));
        }
        let until = Instant::now() + limit_wait(self.budget.step);
        loop {
            if self.running.is_revoked() {
                self.running.kill_and_cleanup();
                return Err(self.fail(revoked()));
            }
            let exited = self.running.exited();
            if self.running.is_revoked() {
                self.running.kill_and_cleanup();
                return Err(self.fail(revoked()));
            }
            if let Some(status) = exited {
                self.running.cleanup_files();
                if self.running.is_revoked() {
                    self.running.kill_and_cleanup();
                    return Err(self.fail(revoked()));
                }
                self.ended = Some(Refusal::new(CHILD_ENDED, "the native child was reaped"));
                return Ok(status);
            }
            if Instant::now() >= until {
                if self.running.is_revoked() {
                    self.running.kill_and_cleanup();
                    return Err(self.fail(revoked()));
                }
                let refusal = Refusal::new(
                    CHILD_OUT_OF_BUDGET,
                    format!(
                        "{}: the native child did not exit within {} ms",
                        self.budget.setting,
                        self.budget.step.as_millis()
                    ),
                );
                return Err(self.fail(refusal));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[cfg(not(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )))]
    pub fn reap(self) -> Result<ExitStatus, Refusal> {
        Err(Refusal::new(FENCE_NOT_PROVED, "unsupported platform"))
    }
}

impl Drop for NativeChildLease {
    fn drop(&mut self) {
        #[cfg(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ))]
        {
            self.stream = None;
        }
        self.running.kill_and_cleanup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use proptest::prelude::*;
    use serde_json::Value;

    const TEST_SETTING: Name = Name::new("test.native.budget");

    fn dummy_budget() -> ChildBudget {
        ChildBudget {
            step: Duration::from_secs(5),
            answer_bytes: 1 << 20,
            frame_bytes: 4096,
            memory_bytes: 1 << 30,
            processes: 16,
            descriptors: 64,
            setting: TEST_SETTING,
        }
    }

    fn sample_pins() -> NativePins {
        NativePins {
            model: "blake3:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
            tokenizer: "blake3:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                .into(),
            template: "none".into(),
            runtime: "neon-cpu".into(),
            features: "cpu".into(),
            backend: "cpu".into(),
            library_version: "1.0.0".into(),
            kernel_sha256: "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210"
                .into(),
        }
    }

    #[test]
    fn observe_and_serve_configs_have_exact_key_sets() {
        let obs: Value = serde_json::to_value(ObserveConfig {
            pages: 2,
            input_encoding: INPUT_ENCODING_TEXT_JSON,
            model_fd: 0,
        })
        .expect("serialize observe config");
        let obs_obj = obs.as_object().expect("observe object");
        assert_eq!(obs_obj.len(), 3);
        assert_eq!(obs_obj["pages"], 2);
        assert_eq!(obs_obj["input_encoding"], "text_json");
        assert_eq!(obs_obj["model_fd"], 0);

        let pins = sample_pins();
        let srv: Value = serde_json::to_value(ServeConfig {
            pages: 4,
            input_encoding: INPUT_ENCODING_TEXT_JSON,
            model_fd: 0,
            pins: &pins,
        })
        .expect("serialize serve config");
        let srv_obj = srv.as_object().expect("serve object");
        assert_eq!(srv_obj.len(), 4);
        assert_eq!(srv_obj["pages"], 4);
        assert_eq!(srv_obj["input_encoding"], "text_json");
        assert_eq!(srv_obj["model_fd"], 0);
        let pins_obj = srv_obj["pins"].as_object().expect("pins object");
        assert_eq!(pins_obj.len(), 8);
        for key in [
            "model",
            "tokenizer",
            "template",
            "runtime",
            "features",
            "backend",
            "library_version",
            "kernel_sha256",
        ] {
            assert!(pins_obj.contains_key(key), "missing pins key {key}");
            assert!(
                pins_obj[key].is_string(),
                "pins key {key} must be a JSON string"
            );
        }
    }

    #[test]
    fn native_pins_rejects_array_features() {
        let mut val = serde_json::to_value(sample_pins()).expect("serialize pins");
        val["features"] = serde_json::json!(["cpu"]);
        assert!(
            serde_json::from_value::<NativePins>(val).is_err(),
            "NativePins must reject JSON array for features"
        );
    }

    #[test]
    fn spec_and_build_validation_refuse_with_contract_words() {
        let hash = ContentHash::of(b"fake-binary");
        let grant = Id::of(Purpose::new("test.native.grant"), &[b"g1"]);
        let bad_pages = NativeLaunchSpec {
            build: hash,
            grant,
            budget: dummy_budget(),
            pages: 0,
            input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
            run_root: None,
        };
        let bad_encoding = NativeLaunchSpec {
            pages: 2,
            input_encoding: "chat_json".into(),
            ..bad_pages.clone()
        };
        let valid_spec = NativeLaunchSpec {
            pages: 2,
            input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
            ..bad_pages.clone()
        };

        let empty_sup = NativeSupervisor::new(Vec::new());
        #[cfg(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ))]
        {
            assert_eq!(
                empty_sup.observe(&bad_pages, b"m").unwrap_err().word,
                CHILD_NOT_STARTED
            );
            assert_eq!(
                empty_sup
                    .serve(&bad_encoding, &sample_pins(), b"m")
                    .err()
                    .expect("refused")
                    .word,
                CHILD_NOT_STARTED
            );
            assert_eq!(
                empty_sup.observe(&valid_spec, b"m").unwrap_err().word,
                CHILD_BUILD_NOT_DECLARED
            );
            let conflicting = NativeSupervisor::new(vec![
                PinnedBuild {
                    hash,
                    program: PathBuf::from("/bin/true"),
                    args: Vec::new(),
                },
                PinnedBuild {
                    hash,
                    program: PathBuf::from("/bin/false"),
                    args: Vec::new(),
                },
            ]);
            assert_eq!(
                conflicting.observe(&valid_spec, b"m").unwrap_err().word,
                CHILD_BUILD_NOT_DECLARED
            );
        }
    }

    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    #[test]
    fn sealed_readonly_memfd_is_strictly_readonly_sealed_and_exact() {
        use std::io::Read;
        for payload in [&b""[..], &b"hello neon model"[..], &[0xAB; 65537][..]] {
            let ro = linux::SealedReadOnlyFd::from_bytes(payload).expect("sealed ro memfd");
            let fd = ro.as_raw_fd();
            // Attempting to write to the reopened O_RDONLY descriptor must fail.
            let dup = {
                use std::os::fd::BorrowedFd;
                #[allow(unsafe_code)]
                let borrowed = unsafe { BorrowedFd::borrow_raw(fd) };
                borrowed.try_clone_to_owned().expect("dup fd")
            };
            let mut f = std::fs::File::from(dup);
            assert!(
                f.write_all(b"x").is_err(),
                "writing O_RDONLY memfd must fail"
            );
            let mut got = Vec::new();
            f.read_to_end(&mut got).expect("read sealed memfd");
            assert_eq!(got, payload);
            drop(ro);
        }
    }

    proptest! {
        #[test]
        fn frame_length_bounds_distinguish_malformed_from_budget(
            len in any::<u64>(),
            answer_bytes in 0u64..=(MAX_FRAME_PAYLOAD_BYTES * 2),
        ) {
            let res = validate_frame_length(len, answer_bytes, &TEST_SETTING);
            if len > MAX_FRAME_PAYLOAD_BYTES {
                prop_assert_eq!(res.unwrap_err().word, CHILD_ENDED);
            } else if len > answer_bytes {
                let err = res.unwrap_err();
                prop_assert_eq!(err.word, CHILD_OUT_OF_BUDGET);
                prop_assert!(err.why.contains(TEST_SETTING.as_str()));
            } else {
                prop_assert_eq!(res.unwrap() as u64, len);
            }
        }

        #[test]
        fn frame_header_encoding_roundtrips_within_ceiling(len in 0usize..=(1 << 20)) {
            let hdr = encode_frame_header(len, &TEST_SETTING).expect("within ceiling");
            prop_assert_eq!(u64::from_be_bytes(hdr), len as u64);
        }

        #[test]
        fn native_pins_json_roundtrip(
            model in "[a-z0-9:]{1,32}",
            tokenizer in "[a-z0-9:]{1,32}",
            template in "[a-z0-9_-]{1,16}",
            runtime in "[a-z0-9_-]{1,16}",
            features in "[a-z0-9,_-]{0,48}",
            backend in "[a-z0-9_-]{1,16}",
            library_version in "[0-9.]{1,16}",
            kernel_sha256 in "[0-9a-f]{1,64}",
        ) {
            let pins = NativePins {
                model,
                tokenizer,
                template,
                runtime,
                features,
                backend,
                library_version,
                kernel_sha256,
            };
            let encoded = serde_json::to_vec(&pins).expect("serialize");
            let value: Value = serde_json::from_slice(&encoded).expect("json value");
            let obj = value.as_object().expect("json object");
            prop_assert_eq!(obj.len(), 8);
            prop_assert!(obj.values().all(Value::is_string));
            let decoded: NativePins = serde_json::from_slice(&encoded).expect("deserialize");
            prop_assert_eq!(decoded, pins);
        }

        #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
        #[test]
        fn scm_rights_parser_never_panics_on_arbitrary_control_bytes(
            control in proptest::collection::vec(any::<u8>(), 0..256),
        ) {
            let fds = linux::parse_scm_rights_fds(&control);
            prop_assert!(fds.len() <= control.len() / 4);
        }

        #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
        #[test]
        fn revoked_result_gate_overrides_every_io_outcome(
            kind in 0u8..7,
            revoked_flag in any::<bool>(),
        ) {
            let input: Result<u8, linux::IoError> = match kind {
                0 => Ok(42),
                1 => Err(linux::IoError::Timeout),
                2 => Err(linux::IoError::TooLarge),
                3 => Err(linux::IoError::Eof),
                4 => Err(linux::IoError::Revoked),
                5 => Err(linux::IoError::ControlTruncated),
                _ => Err(linux::IoError::Os(std::io::Error::from_raw_os_error(32))),
            };
            let gated = linux::check_revoked_result(input, &|| revoked_flag);
            if revoked_flag {
                prop_assert!(matches!(gated, Err(linux::IoError::Revoked)));
            } else {
                match kind {
                    0 => prop_assert!(matches!(gated, Ok(42))),
                    1 => prop_assert!(matches!(gated, Err(linux::IoError::Timeout))),
                    2 => prop_assert!(matches!(gated, Err(linux::IoError::TooLarge))),
                    3 => prop_assert!(matches!(gated, Err(linux::IoError::Eof))),
                    4 => prop_assert!(matches!(gated, Err(linux::IoError::Revoked))),
                    5 => prop_assert!(matches!(gated, Err(linux::IoError::ControlTruncated))),
                    _ => prop_assert!(matches!(gated, Err(linux::IoError::Os(_)))),
                }
            }
        }
    }

    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    #[test]
    fn linux_io_helpers_return_revoked_when_peer_close_wakes_poll() {
        use std::sync::Barrier;

        // 1. recv_exact_io: peer closes while blocked in ppoll -> POLLIN|POLLHUP -> IoError::Revoked
        {
            let (reader, writer) = UnixStream::pair().expect("pair");
            let revoked_flag = Arc::new(AtomicBool::new(false));
            let barrier = Arc::new(Barrier::new(2));
            let res = std::thread::scope(|scope| {
                let r_flag = Arc::clone(&revoked_flag);
                let b = Arc::clone(&barrier);
                scope.spawn(move || {
                    b.wait();
                    std::thread::sleep(Duration::from_millis(20));
                    r_flag.store(true, Ordering::SeqCst);
                    drop(writer);
                });
                let mut buf = [0u8; 8];
                barrier.wait();
                linux::recv_exact_io(
                    reader.as_raw_fd(),
                    &mut buf,
                    Instant::now() + Duration::from_secs(5),
                    || revoked_flag.load(Ordering::SeqCst),
                )
            });
            assert!(
                matches!(res, Err(linux::IoError::Revoked)),
                "recv_exact_io returned {res:?} instead of Revoked"
            );
        }

        // 2. read_stdout (both observe & serve modes): peer closes while blocked in ppoll -> Revoked
        for stop_at_newline in [false, true] {
            let (reader, writer) = UnixStream::pair().expect("pair");
            let revoked_flag = Arc::new(AtomicBool::new(false));
            let barrier = Arc::new(Barrier::new(2));
            let res = std::thread::scope(|scope| {
                let r_flag = Arc::clone(&revoked_flag);
                let b = Arc::clone(&barrier);
                scope.spawn(move || {
                    b.wait();
                    std::thread::sleep(Duration::from_millis(20));
                    r_flag.store(true, Ordering::SeqCst);
                    drop(writer);
                });
                barrier.wait();
                linux::read_stdout(
                    reader.as_raw_fd(),
                    stop_at_newline,
                    1024,
                    Instant::now() + Duration::from_secs(5),
                    || revoked_flag.load(Ordering::SeqCst),
                )
            });
            assert!(
                matches!(res, Err(linux::IoError::Revoked)),
                "read_stdout(stop_at_newline={stop_at_newline}) returned {res:?} instead of Revoked"
            );
        }

        // 3. send_slice_all & send_one_byte_with_fd: full socket buffer blocks ppoll(POLLOUT),
        //    then revoke + peer close wakes ppoll with POLLERR|POLLHUP -> IoError::Revoked
        for with_region in [false, true] {
            let (mut tx, rx) = UnixStream::pair().expect("pair");
            tx.set_nonblocking(true).expect("set nonblocking");
            let filler = [0x5Au8; 4096];
            loop {
                match tx.write(&filler) {
                    Ok(0) => break,
                    Ok(_) => continue,
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(err) => panic!("unexpected fill error: {err}"),
                }
            }
            let region = with_region
                .then(|| linux::SealedReadOnlyFd::from_bytes(b"region").expect("sealed region"));
            let revoked_flag = Arc::new(AtomicBool::new(false));
            let barrier = Arc::new(Barrier::new(2));
            let header = 16u64.to_be_bytes();
            let payload = [0xABu8; 16];
            let res = std::thread::scope(|scope| {
                let r_flag = Arc::clone(&revoked_flag);
                let b = Arc::clone(&barrier);
                scope.spawn(move || {
                    b.wait();
                    std::thread::sleep(Duration::from_millis(20));
                    r_flag.store(true, Ordering::SeqCst);
                    drop(rx);
                });
                barrier.wait();
                linux::send_frame_io(
                    tx.as_raw_fd(),
                    &header,
                    &payload,
                    region.as_ref(),
                    Instant::now() + Duration::from_secs(5),
                    || revoked_flag.load(Ordering::SeqCst),
                )
            });
            assert!(
                matches!(res, Err(linux::IoError::Revoked)),
                "send_frame_io(with_region={with_region}) returned {res:?} instead of Revoked"
            );
        }
    }
}
