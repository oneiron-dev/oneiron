//! Fenced native child lease for Codec v1 inference workers (Neon channel).
//!
//! Launches a pinned native executable from a sealed copy behind Linux
//! [`Fence::landlock_run_admitting`] (`sockets: true`) on Linux (`x86_64` / `aarch64`) or macOS
//! Seatbelt (`sandbox-exec`, carrying a visible [`super::FENCE_UNPROVEN_BADGE`] if Seatbelt
//! cannot be proved on the host) with a private `0700` run directory, strict config JSON,
//! read-only sealed model descriptor on fd 0, stdout line handshake (`observe` identity JSON /
//! `serve` `ready`), peer-authenticated `AF_UNIX` stream, and framed Codec v1 / `SCM_RIGHTS`
//! exchange.
//!
//! Off Linux (`x86_64` / `aarch64`) and macOS, every native lease launch is refused with
//! [`FENCE_NOT_PROVED`].

#[cfg(not(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
)))]
use super::FENCE_NOT_PROVED;
use super::{
    CHILD_BUILD_NOT_DECLARED, CHILD_BUILD_NOT_PINNED, CHILD_ENDED, CHILD_NOT_STARTED,
    CHILD_OUT_OF_BUDGET, ChildBudget, FenceRecord, PinnedBuild, SIGKILL, revoked,
};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_pack_api::ContentHash;
#[cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
))]
use core_pack_api::runner::limit_wait;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;
#[cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
))]
use std::{
    io::Write,
    os::{
        fd::{AsRawFd, RawFd},
        unix::net::UnixStream,
    },
    process::Child,
    time::Instant,
};

#[cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
))]
mod channel;

#[cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
))]
mod launch;

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod linux;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use linux as platform;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;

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

/// The start of a worker that loads its models by request: it names none, and no pins.
#[derive(Serialize)]
struct DeviceConfig {
    mode: &'static str,
    gpu_budget_bytes: u64,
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

#[cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
))]
struct NativeRunning {
    child: Mutex<Child>,
    grant: Id,
    gate: Mutex<Option<std::fs::File>>,
    guest: (u32, platform::NativeProcessHandle),
    run_dir: PathBuf,
    config_path: PathBuf,
    socket_path: Option<PathBuf>,
    revoked: AtomicBool,
    reaped: AtomicBool,
    cleaned: Mutex<bool>,
    _copy: Mutex<Option<platform::SealedExecutable>>,
}

#[cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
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
            let _ = self
                ._copy
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            *cleaned = true;
        }
    }

    fn wait_guest_reaped(&self) {
        platform::wait_guest_reaped(&self.guest);
    }

    fn kill_and_cleanup(&self) {
        self.close_gate();
        {
            let mut child = self.child();
            if !self.reaped.swap(true, Ordering::SeqCst) {
                platform::kill_group(child.id(), SIGKILL);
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
        if !platform::child_ended_unreaped(child.id()) {
            return None;
        }
        platform::kill_group(child.id(), SIGKILL);
        self.reaped.store(true, Ordering::SeqCst);
        let status = child.wait().ok();
        self.wait_guest_reaped();
        status
    }

    fn still_alive(&self) -> bool {
        let child = self.child();
        !self.reaped.load(Ordering::SeqCst) && !platform::child_ended_unreaped(child.id())
    }

    fn fail(&self, refusal: Refusal) -> Refusal {
        self.kill_and_cleanup();
        if self.is_revoked() {
            revoked()
        } else {
            refusal
        }
    }

    fn check_grant(&self) -> Result<(), Refusal> {
        if self.is_revoked() {
            self.kill_and_cleanup();
            return Err(revoked());
        }
        Ok(())
    }

    fn wait_until(
        &self,
        deadline: Instant,
        budget: &ChildBudget,
        subject: &str,
    ) -> Result<ExitStatus, Refusal> {
        loop {
            self.check_grant()?;
            let exited = self.exited();
            self.check_grant()?;
            if let Some(status) = exited {
                self.cleanup_files();
                self.check_grant()?;
                return Ok(status);
            }
            if Instant::now() >= deadline {
                return Err(self.fail(Refusal::new(
                    CHILD_OUT_OF_BUDGET,
                    format!(
                        "{}: {subject} did not exit within {} ms",
                        budget.setting,
                        budget.step.as_millis()
                    ),
                )));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
))]
impl Drop for NativeRunning {
    fn drop(&mut self) {
        self.kill_and_cleanup();
    }
}

#[cfg(not(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
)))]
struct NativeRunning {
    grant: Id,
    revoked: AtomicBool,
}

#[cfg(not(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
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
    sandbox_exec: Option<PathBuf>,
}

impl NativeSupervisor {
    /// Creates a supervisor admitting only the declared pinned builds.
    ///
    /// Declaring the same build hash twice with differing program paths or arguments marks that
    /// hash conflicting so every launch of it is refused with [`CHILD_BUILD_NOT_DECLARED`].
    pub fn new(builds: Vec<PinnedBuild>) -> NativeSupervisor {
        NativeSupervisor {
            builds: super::declared_builds(builds),
            children: Mutex::new(NativeChildren::default()),
            sandbox_exec: None,
        }
    }

    /// Configures an explicit Seatbelt launcher path on macOS (used by tests to exercise the
    /// unproven-fence badge path deterministically without modifying `/usr/bin/sandbox-exec`).
    pub fn with_sandbox_exec(mut self, path: PathBuf) -> Self {
        self.sandbox_exec = Some(path);
        self
    }

    /// Runs `<program> observe <config>` with a read-only model on fd 0 and returns the
    /// worker's single-line JSON identity.
    pub fn observe(&self, spec: &NativeLaunchSpec, model_bytes: &[u8]) -> Result<Vec<u8>, Refusal> {
        self.observe_recorded(spec, model_bytes)
            .map(|(line, _)| line)
    }

    /// Runs `<program> serve <config> <socket>` with a read-only model on fd 0. A lease
    /// requires the exact line `ready`, a private socket and verified peer credentials.
    pub fn serve(
        &self,
        spec: &NativeLaunchSpec,
        pins: &NativePins,
        model_bytes: &[u8],
    ) -> Result<NativeChildLease, Refusal> {
        let config = ServeConfig {
            pages: spec.pages,
            input_encoding: &spec.input_encoding,
            model_fd: 0,
            pins,
        };
        self.serve_config(spec, &config, model_bytes)
    }

    /// Runs `<program> serve <config> <socket>` as [`Self::serve`] does, in the mode that takes its
    /// models later, each by its own request: fd 0 is an empty file, and the room it may fill with
    /// models is the memory its fence leaves it.
    pub fn serve_device(&self, spec: &NativeLaunchSpec) -> Result<NativeChildLease, Refusal> {
        let config = DeviceConfig {
            mode: "device",
            gpu_budget_bytes: spec.budget.memory_bytes,
        };
        self.serve_config(spec, &config, &[])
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

    /// How many children [`Self::revoke`] of `grant` would count now. It only looks: the laboratory's way to know that
    /// a start under way has put its child on the live list.
    #[doc(hidden)]
    pub fn live(&self, grant: &Id) -> usize {
        let children = self.children.lock().unwrap_or_else(PoisonError::into_inner);
        let running = children.running.iter().filter_map(Weak::upgrade);
        running
            .filter(|r| r.grant == *grant && !r.revoked.load(Ordering::SeqCst))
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
    #[cfg(any(
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        target_os = "macos"
    ))]
    stream: Option<UnixStream>,
    budget: ChildBudget,
    run_dir: PathBuf,
    socket_path: PathBuf,
    fence_record: FenceRecord,
    ended: Option<Refusal>,
}

#[cfg(not(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
)))]
impl NativeSupervisor {
    pub fn observe_recorded(
        &self,
        _spec: &NativeLaunchSpec,
        _model_bytes: &[u8],
    ) -> Result<(Vec<u8>, FenceRecord), Refusal> {
        let _ = (&self.builds, &self.sandbox_exec);
        Err(Refusal::new(
            FENCE_NOT_PROVED,
            "native child confinement is only supported on Linux x86_64/aarch64 and macOS",
        ))
    }

    fn serve_config(
        &self,
        _spec: &NativeLaunchSpec,
        _config: &impl Serialize,
        _model_bytes: &[u8],
    ) -> Result<NativeChildLease, Refusal> {
        let _ = &self.builds;
        Err(Refusal::new(
            FENCE_NOT_PROVED,
            "native child confinement is only supported on Linux x86_64/aarch64 and macOS",
        ))
    }
}

#[cfg(not(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
)))]
impl NativeChildLease {
    pub fn send_frame(&mut self, _payload: &[u8]) -> Result<(), Refusal> {
        let _ = (&self.budget, &self.ended);
        Err(Refusal::new(FENCE_NOT_PROVED, "unsupported platform"))
    }

    pub fn send_frame_with_region(
        &mut self,
        _payload: &[u8],
        _region_bytes: &[u8],
    ) -> Result<(), Refusal> {
        Err(Refusal::new(FENCE_NOT_PROVED, "unsupported platform"))
    }

    pub fn recv_frame(&mut self, _timeout: Duration) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(FENCE_NOT_PROVED, "unsupported platform"))
    }

    pub fn frame_waits(&mut self, _timeout: Duration) -> Result<bool, Refusal> {
        Err(Refusal::new(FENCE_NOT_PROVED, "unsupported platform"))
    }

    pub fn is_alive(&self) -> bool {
        false
    }
    pub fn process_id(&self) -> u32 {
        0
    }
    pub fn guest_id(&self) -> Option<u32> {
        None
    }

    pub fn reap(self) -> Result<ExitStatus, Refusal> {
        Err(Refusal::new(FENCE_NOT_PROVED, "unsupported platform"))
    }
}

impl NativeChildLease {
    /// Private `0700` run directory holding the child's config JSON and socket.
    pub fn run_dir(&self) -> &Path {
        &self.run_dir
    }

    /// Path of the child's `0600` `AF_UNIX` socket inside [`Self::run_dir`].
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// Visible record of the fence posture this native worker runs under (including
    /// [`super::FENCE_UNPROVEN_BADGE`] when macOS Seatbelt could not be proved).
    pub fn fence_record(&self) -> &FenceRecord {
        &self.fence_record
    }

    /// Immediately closes the channel, kills and reaps the child tree, and removes all run files.
    pub fn cancel(self) {}
}

#[cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
))]
impl NativeChildLease {
    fn fail(&mut self, refusal: Refusal) -> Refusal {
        self.stream = None;
        let refusal = self.running.fail(refusal);
        self.ended = Some(refusal.clone());
        refusal
    }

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

    fn socket_fd(&mut self) -> Result<RawFd, Refusal> {
        self.stream
            .as_ref()
            .map(AsRawFd::as_raw_fd)
            .ok_or_else(|| self.fail(Refusal::new(CHILD_ENDED, "native child socket is closed")))
    }

    fn map_io_err(&mut self, err: platform::IoError, context: &str, timeout: Duration) -> Refusal {
        if self.running.is_revoked() {
            return self.fail(revoked());
        }
        let refusal = match err {
            platform::IoError::Revoked => revoked(),
            platform::IoError::Timeout => Refusal::new(
                CHILD_OUT_OF_BUDGET,
                format!(
                    "{}: native {context} exceeded {} ms",
                    self.budget.setting,
                    timeout.as_millis()
                ),
            ),
            platform::IoError::TooLarge => Refusal::new(
                CHILD_OUT_OF_BUDGET,
                format!(
                    "{}: native {context} exceeded {} bytes",
                    self.budget.setting, self.budget.answer_bytes
                ),
            ),
            platform::IoError::ControlTruncated => Refusal::new(
                CHILD_ENDED,
                format!("native {context} encountered truncated control message"),
            ),
            platform::IoError::Eof => Refusal::new(
                CHILD_ENDED,
                format!("native child closed socket during {context}"),
            ),
            platform::IoError::Os(why) => {
                Refusal::new(CHILD_ENDED, format!("native {context} failed: {why}"))
            }
        };
        self.fail(refusal)
    }

    /// Sends a Codec v1 frame (`[u64 BE length][payload]`) over the authenticated stream.
    pub fn send_frame(&mut self, payload: &[u8]) -> Result<(), Refusal> {
        self.send(payload, None)
    }

    /// Attaches a sealed read-only descriptor via `SCM_RIGHTS` on the first header byte.
    pub fn send_frame_with_region(
        &mut self,
        payload: &[u8],
        region_bytes: &[u8],
    ) -> Result<(), Refusal> {
        self.send(payload, Some(region_bytes))
    }

    fn send(&mut self, payload: &[u8], region: Option<&[u8]>) -> Result<(), Refusal> {
        self.check_open()?;
        let header = encode_frame_header(payload.len(), &self.budget.setting)
            .map_err(|why| self.fail(why))?;
        let region_fd = region
            .map(platform::SealedReadOnlyFd::from_bytes)
            .transpose()
            .map_err(|why| {
                self.fail(Refusal::new(
                    CHILD_ENDED,
                    format!("could not create sealed read-only region memfd: {why}"),
                ))
            })?;
        let fd = self.socket_fd()?;
        let timeout = limit_wait(self.budget.step);
        let deadline = Instant::now() + timeout;
        platform::send_frame_io(fd, &header, payload, region_fd.as_ref(), deadline, || {
            self.running.is_revoked()
        })
        .map_err(|err| {
            let context = if region.is_some() {
                "send_frame_with_region"
            } else {
                "send_frame"
            };
            self.map_io_err(err, context, timeout)
        })?;
        self.check_open()
    }

    /// Receives a payload within one deadline for the header and body. The transport
    /// closes any unexpected descriptors received via `SCM_RIGHTS`.
    pub fn recv_frame(&mut self, timeout: Duration) -> Result<Vec<u8>, Refusal> {
        self.check_open()?;
        let fd = self.socket_fd()?;
        let wait = limit_wait(timeout);
        let deadline = Instant::now() + wait;
        let mut header = [0u8; FRAME_HEADER_BYTES];
        platform::recv_exact_io(fd, &mut header, deadline, || self.running.is_revoked())
            .map_err(|err| self.map_io_err(err, "recv_frame", wait))?;
        let payload_len = validate_frame_length(
            u64::from_be_bytes(header),
            self.budget.answer_bytes,
            &self.budget.setting,
        )
        .map_err(|why| self.fail(why))?;
        self.check_open()?;
        let mut payload = vec![0u8; payload_len];
        platform::recv_exact_io(fd, &mut payload, deadline, || self.running.is_revoked())
            .map_err(|err| self.map_io_err(err, "recv_frame", wait))?;
        self.check_open()?;
        Ok(payload)
    }

    /// Waits for data or EOF without consuming bytes. A timeout leaves the lease open.
    pub fn frame_waits(&mut self, timeout: Duration) -> Result<bool, Refusal> {
        self.check_open()?;
        let fd = self.socket_fd()?;
        platform::readable_within(fd, timeout)
            .map_err(|why| self.map_io_err(platform::IoError::Os(why), "frame_waits", timeout))
    }

    /// Reports whether the supervised child process and channel are still alive and unrevoked.
    pub fn is_alive(&self) -> bool {
        self.ended.is_none()
            && self
                .stream
                .as_ref()
                .is_some_and(|stream| !platform::stream_closed(stream.as_raw_fd()))
            && !self.running.is_revoked()
            && self.running.still_alive()
    }

    /// Host process ID of the supervised child (process-group leader / watcher).
    pub fn process_id(&self) -> u32 {
        self.running.child().id()
    }

    /// Host-namespace process ID of the confined guest (PID 1 in its private Linux PID namespace).
    pub fn guest_id(&self) -> Option<u32> {
        Some(self.running.guest.0)
    }

    /// Closes the channel and allows `budget.step` for a clean exit. Kills and reaps
    /// the child on timeout, reporting [`CHILD_OUT_OF_BUDGET`].
    pub fn reap(mut self) -> Result<ExitStatus, Refusal> {
        self.stream = None;
        self.running.close_gate();
        if let Err(why) = self.check_open() {
            return Err(self.running.fail(why));
        }
        let until = Instant::now() + limit_wait(self.budget.step);
        self.running
            .wait_until(until, &self.budget, "the native child")
    }
}

impl Drop for NativeChildLease {
    fn drop(&mut self) {
        #[cfg(any(
            all(
                target_os = "linux",
                any(target_arch = "x86_64", target_arch = "aarch64")
            ),
            target_os = "macos"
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
    use serde_json::json;

    const TEST_SETTING: Name = Name::new("test.native.budget");

    fn pins() -> NativePins {
        let word = |name: &str| format!("the {name}");
        NativePins {
            model: word("model"),
            tokenizer: word("tokenizer"),
            template: word("template"),
            runtime: word("runtime"),
            features: word("features"),
            backend: word("backend"),
            library_version: word("library"),
            kernel_sha256: word("kernel"),
        }
    }

    /// The child reads these configurations by their exact keys.
    #[test]
    fn observe_and_serve_configs_have_exact_key_sets() {
        let (pages, input_encoding, model_fd) = (2, INPUT_ENCODING_TEXT_JSON, 0);
        let mut expected = json!({"pages": 2, "input_encoding": "text_json", "model_fd": 0});
        assert_eq!(
            json!(ObserveConfig {
                pages,
                input_encoding,
                model_fd
            }),
            expected
        );
        expected["pins"] = json!({
            "model": "the model", "tokenizer": "the tokenizer", "template": "the template", "runtime": "the runtime",
            "features": "the features", "backend": "the backend", "library_version": "the library", "kernel_sha256": "the kernel",
        });
        assert_eq!(
            json!(ServeConfig {
                pages,
                input_encoding,
                model_fd,
                pins: &pins()
            }),
            expected
        );
    }

    /// A frame's length is judged by the ceiling first, whose breach is a broken child, and then by the budget.
    #[test]
    fn frame_length_bounds_distinguish_malformed_from_budget() {
        for (len, allowed, word) in [
            (MAX_FRAME_PAYLOAD_BYTES + 1, u64::MAX, Some(CHILD_ENDED)),
            (101, 100, Some(CHILD_OUT_OF_BUDGET)),
            (100, 100, None),
        ] {
            let judged = validate_frame_length(len, allowed, &TEST_SETTING);
            assert_eq!(judged.err().map(|refusal| refusal.word), word);
        }
        assert_eq!(
            encode_frame_header(258, &TEST_SETTING).unwrap(),
            258u64.to_be_bytes()
        );
    }

    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    mod on_linux {
        use super::*;

        /// A launch that asks for no page or an encoding nobody speaks is not started; one whose build is not declared, or
        /// is declared twice for two programs, is refused as that.
        #[test]
        fn spec_and_build_validation_refuse_with_contract_words() {
            let hash = ContentHash::of(b"fake-binary");
            let budget = ChildBudget {
                step: Duration::from_secs(5),
                answer_bytes: 1 << 20,
                frame_bytes: 4096,
                memory_bytes: 1 << 30,
                processes: 16,
                descriptors: 64,
                setting: TEST_SETTING,
            };
            let good = NativeLaunchSpec {
                build: hash,
                grant: Id::of(Purpose::new("test.native.grant"), &[b"g1"]),
                budget,
                pages: 2,
                input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
                run_root: None,
            };
            let build = |program: &str| PinnedBuild {
                hash,
                program: program.into(),
                args: Vec::new(),
            };
            let twice = vec![build("/bin/true"), build("/bin/false")];
            for (builds, spec, word) in [
                (
                    vec![],
                    NativeLaunchSpec {
                        pages: 0,
                        ..good.clone()
                    },
                    CHILD_NOT_STARTED,
                ),
                (
                    vec![],
                    NativeLaunchSpec {
                        input_encoding: "chat_json".into(),
                        ..good.clone()
                    },
                    CHILD_NOT_STARTED,
                ),
                (vec![], good.clone(), CHILD_BUILD_NOT_DECLARED),
                (twice, good, CHILD_BUILD_NOT_DECLARED),
            ] {
                let supervisor = NativeSupervisor::new(builds);
                assert_eq!(supervisor.observe(&spec, b"m").unwrap_err().word, word);
                assert_eq!(
                    supervisor.serve(&spec, &pins(), b"m").err().unwrap().word,
                    word
                );
            }
        }

        /// What `io` ends with when its lease is revoked, and the far end closed, as it waits.
        fn revoked_as_it_waits<T>(
            far: UnixStream,
            io: impl FnOnce(Instant, &dyn Fn() -> bool) -> Result<T, linux::IoError>,
        ) {
            let revoked = AtomicBool::new(false);
            let end = std::thread::scope(|scope| {
                scope.spawn(|| {
                    std::thread::sleep(Duration::from_millis(20));
                    revoked.store(true, Ordering::SeqCst);
                    drop(far);
                });
                io(Instant::now() + Duration::from_secs(5), &|| {
                    revoked.load(Ordering::SeqCst)
                })
            });
            assert!(matches!(end, Err(linux::IoError::Revoked)));
        }

        /// Whatever a read or a write was waiting for, a revoked lease ends it as revoked.
        #[test]
        fn linux_io_helpers_return_revoked_when_peer_close_wakes_poll() {
            let (near, far) = UnixStream::pair().unwrap();
            revoked_as_it_waits(far, |until, revoked| {
                linux::recv_exact_io(near.as_raw_fd(), &mut [0; 8], until, revoked)
            });
            for to_the_line in [false, true] {
                let (near, far) = UnixStream::pair().unwrap();
                revoked_as_it_waits(far, |until, revoked| {
                    linux::read_stdout(near.as_raw_fd(), to_the_line, 1024, until, revoked)
                });
            }
            for region in [
                None,
                Some(linux::SealedReadOnlyFd::from_bytes(b"region").unwrap()),
            ] {
                let (mut near, far) = UnixStream::pair().unwrap();
                near.set_nonblocking(true).unwrap();
                while near.write(&[0; 4096]).is_ok() {}
                revoked_as_it_waits(far, |until, revoked| {
                    linux::send_frame_io(
                        near.as_raw_fd(),
                        &16u64.to_be_bytes(),
                        &[1; 16],
                        region.as_ref(),
                        until,
                        revoked,
                    )
                });
            }
            assert!(matches!(
                linux::check_revoked_result(Ok(1), &|| false),
                Ok(1)
            ));
            assert!(matches!(
                linux::check_revoked_result(Err::<u8, _>(linux::IoError::Eof), &|| true),
                Err(linux::IoError::Revoked)
            ));
            assert!(linux::parse_scm_rights_fds(&[0xff; 40]).is_empty());
        }
    }

    #[test]
    fn neon_seatbelt_profile_and_unproven_badge_hold_cross_platform() {
        use super::super::seatbelt::{
            FENCE_UNPROVEN_BADGE, SEATBELT_RUN_FENCE, SeatbeltPolicy, render_profile,
        };
        let run_dir = PathBuf::from("/private/tmp/nf-010203040506");
        let policy = SeatbeltPolicy::for_neon_worker(
            PathBuf::from("/private/tmp/oneiron-build-112233/build"),
            vec![PathBuf::from("/usr"), PathBuf::from("/bin")],
            run_dir,
        );
        let profile = render_profile(&policy).expect("render neon seatbelt profile");
        assert!(profile.contains("(deny default)"));
        assert!(profile.contains("(deny network*)"));
        assert!(
            profile.contains(r#"(allow file-write* (subpath "/private/tmp/nf-010203040506"))"#)
        );
        assert!(
            profile.contains(r#"(allow network-bind (subpath "/private/tmp/nf-010203040506"))"#)
        );
        assert!(profile.contains("(deny network-outbound (remote ip))"));

        let sup = NativeSupervisor::new(Vec::new())
            .with_sandbox_exec(PathBuf::from("/nonexistent/sandbox-exec"));
        assert_eq!(
            sup.sandbox_exec.as_deref(),
            Some(Path::new("/nonexistent/sandbox-exec"))
        );

        let rec = FenceRecord::unproven(SEATBELT_RUN_FENCE, "sandbox-exec missing");
        assert!(rec.is_unproven());
        assert_eq!(rec.badge(), Some(&FENCE_UNPROVEN_BADGE));
    }

    #[cfg(any(
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        target_os = "macos"
    ))]
    mod on_unix {
        use super::*;
        use std::io::Read;
        use std::os::unix::process::CommandExt;
        use std::process::{Command, Stdio};

        fn spawn_test_lease() -> (NativeChildLease, UnixStream) {
            let run_dir = platform::create_private_run_dir(Some(&std::env::temp_dir()))
                .expect("create private run dir");
            let child = Command::new("/bin/sleep")
                .arg("60")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
                .expect("spawn sleep child");
            let (near, far) = UnixStream::pair().expect("unix stream pair");
            let pid = child.id();
            #[cfg(all(
                target_os = "linux",
                any(target_arch = "x86_64", target_arch = "aarch64")
            ))]
            let guest = (
                pid,
                super::super::super::linux::process_handle(pid).expect("linux process handle"),
            );
            #[cfg(target_os = "macos")]
            let guest = platform::find_guest(pid).expect("macos guest handle");

            let config_path = run_dir.join("config.json");
            let socket_path = run_dir.join("neon.sock");
            let grant = Id::of(Purpose::new("test.native.is_alive"), &[b"grant"]);
            let running = Arc::new(NativeRunning {
                child: Mutex::new(child),
                grant,
                gate: Mutex::new(None),
                guest,
                run_dir: run_dir.clone(),
                config_path,
                socket_path: Some(socket_path.clone()),
                revoked: AtomicBool::new(false),
                reaped: AtomicBool::new(false),
                cleaned: Mutex::new(false),
                _copy: Mutex::new(None),
            });
            let budget = ChildBudget {
                step: Duration::from_secs(5),
                answer_bytes: 1 << 20,
                frame_bytes: 4096,
                memory_bytes: 1 << 30,
                processes: 16,
                descriptors: 64,
                setting: TEST_SETTING,
            };
            let lease = NativeChildLease {
                running,
                stream: Some(near),
                budget,
                run_dir,
                socket_path,
                fence_record: FenceRecord::unproven(
                    super::super::super::seatbelt::SEATBELT_RUN_FENCE,
                    "unit test lease",
                ),
                ended: None,
            };
            (lease, far)
        }

        /// `platform::stream_closed` stays false while the peer is open (even with unread bytes
        /// waiting, without consuming them) and turns true once the peer closes its end.
        #[test]
        fn native_stream_closed_detects_open_vs_peer_closed_socket() {
            let (mut near, mut far) = UnixStream::pair().expect("unix stream pair");
            assert!(
                !platform::stream_closed(near.as_raw_fd()),
                "open idle socket must not report closed"
            );

            far.write_all(b"ping").expect("write unread data");
            assert!(
                !platform::stream_closed(near.as_raw_fd()),
                "open socket with unread bytes must not report closed"
            );

            let mut buf = [0u8; 4];
            near.read_exact(&mut buf)
                .expect("stream_closed must not consume unread bytes");
            assert_eq!(&buf, b"ping");
            assert!(
                !platform::stream_closed(near.as_raw_fd()),
                "open socket after draining unread bytes must not report closed"
            );

            #[cfg(target_os = "linux")]
            {
                far.shutdown(std::net::Shutdown::Write)
                    .expect("shutdown peer writes");
                assert!(
                    platform::stream_closed(near.as_raw_fd()),
                    "peer write shutdown must be visible before the descriptor closes"
                );
            }

            far.shutdown(std::net::Shutdown::Both)
                .expect("shutdown peer socket");
            drop(far);
            assert!(
                platform::stream_closed(near.as_raw_fd()),
                "socket must report closed once peer drops"
            );
        }

        /// A live `NativeChildLease` reports `is_alive() == true` while its child and peer socket
        /// stay open, and drops to `false` on peer close, grant revocation, child exit, or failure.
        #[test]
        fn native_lease_is_alive_true_for_healthy_child_and_false_after_close() {
            let (lease, mut far) = spawn_test_lease();
            assert!(lease.is_alive(), "healthy lease must report alive");
            far.write_all(b"ok").expect("write unread frame bytes");
            assert!(
                lease.is_alive(),
                "healthy lease with unread peer bytes must remain alive"
            );
            // A concurrent fork may still hold a copy of the peer until exec.
            far.shutdown(std::net::Shutdown::Both)
                .expect("shutdown peer socket");
            drop(far);
            assert!(
                !lease.is_alive(),
                "lease must report dead after peer closes socket"
            );
            drop(lease);

            let (lease_revoked, _far_revoked) = spawn_test_lease();
            assert!(lease_revoked.is_alive());
            lease_revoked.running.revoked.store(true, Ordering::SeqCst);
            assert!(!lease_revoked.is_alive(), "revoked lease must report dead");
            drop(lease_revoked);

            let (lease_exited, _far_exited) = spawn_test_lease();
            assert!(lease_exited.is_alive());
            let _ = lease_exited.running.child().kill();
            let deadline = Instant::now() + Duration::from_secs(2);
            while lease_exited.is_alive() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(
                !lease_exited.is_alive(),
                "lease must report dead after child exits even with peer socket open"
            );
            drop(lease_exited);

            let (mut lease_ended, _far_ended) = spawn_test_lease();
            assert!(lease_ended.is_alive());
            let _ = lease_ended.fail(Refusal::new(CHILD_ENDED, "ended in test"));
            assert!(!lease_ended.is_alive(), "ended lease must report dead");
        }
    }
}
