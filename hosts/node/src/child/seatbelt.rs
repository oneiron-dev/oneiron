//! Cross-platform macOS Seatbelt (SBPL) profile generation and visible fence-posture records
//! (`oneiron-arch-0066-self-healing-v1.md:196`).
//!
//! Kept cross-platform (no macOS-only imports) so Seatbelt profile generation for both ordinary
//! resident children and the Neon inference channel worker, along with unproven-fence badge
//! recording, is verified on Linux as well as macOS.

use core_base::register::Name;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

/// Default path of Apple's Seatbelt launcher on macOS.
pub const DEFAULT_SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
/// The name of the macOS Seatbelt fence ([`super::Fence::seatbelt`]).
pub const SEATBELT_FENCE: Name = Name::new("host.fence.macos_seatbelt");
/// The name of the macOS Seatbelt fence with a run's own folder to write in
/// ([`super::Fence::seatbelt_run`]).
pub const SEATBELT_RUN_FENCE: Name = Name::new("host.fence.macos_seatbelt_run");
/// Visible badge recorded on a run record when the host could not prove the platform fence
/// (`oneiron-arch-0066-self-healing-v1.md:196`: "the run goes on with a visible unproven badge").
pub const FENCE_UNPROVEN_BADGE: Name = Name::new("host.fence.unproven");

/// Standard macOS runtime system locations required read-only by dyld and libSystem for every
/// dynamically linked macOS binary. Never granted write access.
pub const MACOS_RUNTIME_READABLE: &[&str] = &[
    "/usr/lib",
    "/System/Library",
    "/System/Volumes/Preboot/Cryptexes",
    "/Library/Apple",
    "/private/var/db/dyld",
];

/// Subset of [`MACOS_RUNTIME_READABLE`] that may also be mapped executable / exec'd.
const MACOS_RUNTIME_EXEC: &[&str] = &[
    "/usr/lib",
    "/System/Library",
    "/System/Volumes/Preboot/Cryptexes",
    "/Library/Apple",
];

/// Whether a fence was proved on this machine or proceeded with a visible unproven badge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FenceProof {
    Proved,
    Unproven,
}

/// Tracking mechanism used on an unfenced (`FenceProof::Unproven`) run.
///
/// Carried ONLY on an unproven [`FenceRecord`]; a proved fence record never carries or serializes
/// this field so fenced run records remain byte-for-byte unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnfencedTracking {
    /// Setting off: public calls only (`kqueue` + child/PGID walks).
    Public,
    /// Setting on and runtime responsible-process calls succeeded (added to public tracker).
    PublicAndResponsible,
    /// Setting on, but runtime symbol missing or call failed; public tracker held alone.
    PublicFallbackUnavailable,
}

impl UnfencedTracking {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::PublicAndResponsible => "public_and_responsible",
            Self::PublicFallbackUnavailable => "public_fallback_unavailable",
        }
    }
}

/// Type-enforced posture of a child's fence: an unproven run always carries
/// [`FENCE_UNPROVEN_BADGE`], a non-empty reason, and its [`UnfencedTracking`] means; a proved run
/// never carries any of them.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FencePosture {
    Proved,
    Unproven {
        badge: Name,
        reason: String,
        tracking: UnfencedTracking,
    },
}

/// Visible record of the fence posture a child or Neon worker ran under.
///
/// Structural invariant (enforced by constructors and deserialization):
/// - `proved() == true` iff `badge() == None`, `reason() == None`, and `tracking() == None`
/// - `proved() == false` iff `badge() == Some(&FENCE_UNPROVEN_BADGE)`, `reason().is_some()`,
///   and `tracking().is_some()`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FenceRecord {
    fence: Name,
    posture: FencePosture,
}

impl FenceRecord {
    /// A fence that was probed and proved active on this machine.
    pub fn proved(fence: Name) -> Self {
        Self {
            fence,
            posture: FencePosture::Proved,
        }
    }

    /// A run that proceeded when the fence could not be proved on this machine, carrying the
    /// visible [`FENCE_UNPROVEN_BADGE`] marker, non-empty reason, and default public tracking.
    pub fn unproven(fence: Name, reason: impl Into<String>) -> Self {
        Self::unproven_with_tracking(fence, reason, UnfencedTracking::Public)
    }

    /// An unproven run record naming the exact [`UnfencedTracking`] means used to follow its
    /// processes.
    pub fn unproven_with_tracking(
        fence: Name,
        reason: impl Into<String>,
        tracking: UnfencedTracking,
    ) -> Self {
        let reason = reason.into();
        let reason = if reason.trim().is_empty() {
            "platform fence could not be proved on this host".to_string()
        } else {
            reason
        };
        Self {
            fence,
            posture: FencePosture::Unproven {
                badge: FENCE_UNPROVEN_BADGE,
                reason,
                tracking,
            },
        }
    }

    /// Sets `tracking` on an unproven record; a proved record is returned unchanged so fenced
    /// records never emit unfenced tracking metadata.
    pub fn with_tracking(mut self, next: UnfencedTracking) -> Self {
        if let FencePosture::Unproven { tracking, .. } = &mut self.posture {
            *tracking = next;
        }
        self
    }

    pub fn fence(&self) -> &Name {
        &self.fence
    }

    pub fn is_proved(&self) -> bool {
        matches!(self.posture, FencePosture::Proved)
    }

    pub fn is_unproven(&self) -> bool {
        !self.is_proved()
    }

    pub fn proof(&self) -> FenceProof {
        if self.is_proved() {
            FenceProof::Proved
        } else {
            FenceProof::Unproven
        }
    }

    /// Visible badge when unproven (`Some(&FENCE_UNPROVEN_BADGE)`), `None` when proved.
    pub fn badge(&self) -> Option<&Name> {
        match &self.posture {
            FencePosture::Proved => None,
            FencePosture::Unproven { badge, .. } => Some(badge),
        }
    }

    /// Why the fence could not be proved, when unproven.
    pub fn reason(&self) -> Option<&str> {
        match &self.posture {
            FencePosture::Proved => None,
            FencePosture::Unproven { reason, .. } => Some(reason.as_str()),
        }
    }

    /// How an unfenced run's processes were followed (`None` when proved).
    pub fn tracking(&self) -> Option<UnfencedTracking> {
        match &self.posture {
            FencePosture::Proved => None,
            FencePosture::Unproven { tracking, .. } => Some(*tracking),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct FenceRecordWire {
    fence: Name,
    proved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    badge: Option<Name>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tracking: Option<UnfencedTracking>,
}

impl Serialize for FenceRecord {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        FenceRecordWire {
            fence: self.fence.clone(),
            proved: self.is_proved(),
            badge: self.badge().cloned(),
            reason: self.reason().map(str::to_string),
            tracking: self.tracking(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for FenceRecord {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let wire = FenceRecordWire::deserialize(deserializer)?;
        if wire.proved {
            if wire.badge.is_some() || wire.reason.is_some() || wire.tracking.is_some() {
                return Err(D::Error::custom(
                    "proved FenceRecord must not carry unproven badge, reason, or tracking",
                ));
            }
            Ok(FenceRecord::proved(wire.fence))
        } else {
            let badge = wire.badge.ok_or_else(|| {
                D::Error::custom("unproven FenceRecord must carry host.fence.unproven badge")
            })?;
            if badge != FENCE_UNPROVEN_BADGE {
                return Err(D::Error::custom(format!(
                    "unexpected unproven fence badge: {badge}"
                )));
            }
            let reason = wire
                .reason
                .ok_or_else(|| D::Error::custom("unproven FenceRecord must carry a reason"))?;
            if reason.trim().is_empty() {
                return Err(D::Error::custom("unproven FenceRecord reason is empty"));
            }
            let tracking = wire.tracking.unwrap_or(UnfencedTracking::Public);
            Ok(FenceRecord {
                fence: wire.fence,
                posture: FencePosture::Unproven {
                    badge,
                    reason,
                    tracking,
                },
            })
        }
    }
}

/// Complete filesystem, device, process, and network confinement policy rendered into a macOS
/// Seatbelt (SBPL) profile matching Linux's Landlock + seccomp + network-namespace policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatbeltPolicy {
    /// Absolute path of the sealed executable copy to launch.
    pub executable: PathBuf,
    /// Directories allowed read + execute (never write).
    pub readable: Vec<PathBuf>,
    /// Directories allowed read + write + execute (workspace / run_dir / scratch).
    pub writable: Vec<PathBuf>,
    /// Single regular files carried read + execute (never write).
    pub files: Vec<PathBuf>,
    /// Single local `AF_UNIX` socket files carried for outbound connect (when `sockets == true`).
    pub socket_files: Vec<PathBuf>,
    /// Widened mode (matching Linux's `wide`: `/dev/fd` access for shell redirections, etc.).
    pub wide: bool,
    /// Whether local `AF_UNIX` sockets inside `writable` / `socket_files` are allowed.
    /// IPv4/IPv6 network is ALWAYS denied regardless of this flag (matching Linux's isolated
    /// network namespace with loopback down).
    pub sockets: bool,
    /// True when rendering for the Neon inference channel worker (`child/native/macos.rs`).
    pub neon_channel: bool,
}

impl SeatbeltPolicy {
    /// Policy for an ordinary supervised child or resident sandbox run.
    pub fn for_child(
        executable: PathBuf,
        readable: Vec<PathBuf>,
        writable: Vec<PathBuf>,
        files: Vec<PathBuf>,
        socket_files: Vec<PathBuf>,
        wide: bool,
        sockets: bool,
    ) -> Self {
        Self {
            executable,
            readable,
            writable,
            files,
            socket_files,
            wide,
            sockets,
            neon_channel: false,
        }
    }

    /// Policy for a confined Neon inference channel worker (`observe` / `serve`), matching Linux
    /// `Fence::landlock_run_admitting(..., sockets: true)`:
    /// - reads system runtime and `readable` folders read-only
    /// - reads/writes its private `0700` `run_dir` (`config.json` and `neon.sock`)
    /// - accesses `/dev/urandom`, `/dev/random`, `/dev/null`, `/dev/zero`
    /// - allows local `AF_UNIX` bind/connect ONLY inside `run_dir`, denying all IPv4/IPv6 network
    pub fn for_neon_worker(executable: PathBuf, readable: Vec<PathBuf>, run_dir: PathBuf) -> Self {
        Self {
            executable,
            readable,
            writable: vec![run_dir],
            files: Vec::new(),
            socket_files: Vec::new(),
            wide: true,
            sockets: true,
            neon_channel: true,
        }
    }
}

fn is_outside_paths(candidate: &Path, paths: &[PathBuf]) -> bool {
    candidate.is_absolute() && !paths.iter().any(|allow| candidate.starts_with(allow))
}

/// Selects the first candidate directory that is neither equal to nor inside any path in
/// `allowed`.
///
/// Used by macOS Seatbelt probing so the probe canary file is always created outside every
/// admitted readable, writable, or carried path (for example when `TMPDIR` itself is admitted as
/// scratch).
pub fn choose_canary_base(candidates: &[PathBuf], allowed: &[PathBuf]) -> Option<PathBuf> {
    candidates
        .iter()
        .find(|cand| is_outside_paths(cand, allowed))
        .cloned()
}

/// Which active filesystem denial(s) a Seatbelt probe canary directory proves for a policy.
///
/// Every variant requires at least one active denial (`ReadAndWrite` or `WriteOnly`), so an
/// allow-only probe plan that proves no confinement cannot be represented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatbeltProbeKind {
    /// Canary base is outside all readable, writable, and carried paths:
    /// proves Seatbelt denies both reading a canary file and writing a new file there.
    ReadAndWrite,
    /// Canary base is readable (for example `--admit read:/`) but outside all writable paths:
    /// proves Seatbelt still enforces the write fence (alongside network and same-sandbox daemon
    /// confinement).
    WriteOnly,
}

/// Type-enforced Seatbelt denial probe plan: can only be constructed by [`plan_seatbelt_probes`]
/// / [`plan_seatbelt_probe`] with an absolute canary base outside the corresponding admitted
/// paths and an active denial kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatbeltProbePlan {
    base: PathBuf,
    kind: SeatbeltProbeKind,
}

impl SeatbeltProbePlan {
    pub fn base(&self) -> &Path {
        &self.base
    }

    pub fn kind(&self) -> SeatbeltProbeKind {
        self.kind
    }

    pub fn proves_read_denial(&self) -> bool {
        matches!(self.kind, SeatbeltProbeKind::ReadAndWrite)
    }

    /// Both kinds require a canary outside the writable paths.
    pub fn proves_write_denial(&self) -> bool {
        true
    }
}

/// Plans every enforceable Seatbelt denial probe across `candidates` in preference order:
/// 1. Every candidate outside both `read_allowed` and `write_allowed` as
///    [`SeatbeltProbeKind::ReadAndWrite`] (preserving `candidates` order).
/// 2. Every remaining candidate outside `write_allowed` as [`SeatbeltProbeKind::WriteOnly`]
///    (for example when `--admit read:/` covers every candidate temp dir while writing stays
///    confined to `writable`).
///
/// Returns an empty list (fail closed) when `write_allowed` covers every absolute candidate
/// (for example `--admit write:/`).
pub fn plan_seatbelt_probes(
    candidates: &[PathBuf],
    read_allowed: &[PathBuf],
    write_allowed: &[PathBuf],
) -> Vec<SeatbeltProbePlan> {
    let mut plans = Vec::new();
    let mut seen = BTreeSet::new();
    for cand in candidates {
        if is_outside_paths(cand, read_allowed)
            && is_outside_paths(cand, write_allowed)
            && seen.insert(cand)
        {
            plans.push(SeatbeltProbePlan {
                base: cand.clone(),
                kind: SeatbeltProbeKind::ReadAndWrite,
            });
        }
    }
    for cand in candidates {
        if is_outside_paths(cand, write_allowed) && seen.insert(cand) {
            plans.push(SeatbeltProbePlan {
                base: cand.clone(),
                kind: SeatbeltProbeKind::WriteOnly,
            });
        }
    }
    plans
}

/// Selects the strongest enforceable Seatbelt denial probe plan across `candidates`, or `None`
/// (fail closed) when `write_allowed` covers every candidate temp directory.
pub fn plan_seatbelt_probe(
    candidates: &[PathBuf],
    read_allowed: &[PathBuf],
    write_allowed: &[PathBuf],
) -> Option<SeatbeltProbePlan> {
    plan_seatbelt_probes(candidates, read_allowed, write_allowed)
        .into_iter()
        .next()
}

/// Quotes an absolute path as a safe SBPL string literal, rejecting relative paths and control
/// characters (`\0`, `\n`, `\r`).
pub fn sbpl_quote(path: &Path) -> io::Result<String> {
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("seatbelt path must be absolute: {}", path.display()),
        ));
    }
    let text = path.to_str().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "seatbelt path must be valid UTF-8",
        )
    })?;
    if text.is_empty() || text.bytes().any(|b| matches!(b, 0 | b'\n' | b'\r')) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "seatbelt path contains forbidden control byte",
        ));
    }
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            other => out.push(other),
        }
    }
    out.push('"');
    Ok(out)
}

/// Renders a valid macOS Seatbelt SBPL profile for `policy`.
///
/// Rule precedence in SBPL is last-match-wins:
/// 1. `(deny default)` and explicit `(deny network*)` close every capability by default.
/// 2. Ancestor directories receive `file-read-metadata` on exact `(literal ...)` only so
///    traversal/`realpath`/`getcwd` work without exposing sibling canary files or directories.
/// 3. Runtime libraries, `readable` directories, and carried regular `files` receive read/exec
///    only (never write).
/// 4. `writable` directories (workspace / run_dir / scratch) receive read/write/exec.
/// 5. Network stays completely denied when `sockets == false`; when `sockets == true`, local
///    `AF_UNIX` bind/inbound/outbound is permitted ONLY under `writable` (and outbound connect
///    to carried `socket_files`), followed by explicit IPv4/IPv6 denies.
pub fn render_profile(policy: &SeatbeltPolicy) -> io::Result<String> {
    let exe_q = sbpl_quote(&policy.executable)?;
    let mut readable: Vec<PathBuf> = policy.readable.clone();
    readable.sort();
    readable.dedup();
    let mut writable: Vec<PathBuf> = policy.writable.clone();
    writable.sort();
    writable.dedup();
    let mut files: Vec<PathBuf> = policy.files.clone();
    files.sort();
    files.dedup();
    let mut socket_files: Vec<PathBuf> = policy.socket_files.clone();
    socket_files.sort();
    socket_files.dedup();

    // Validate every path upfront before emitting rules.
    let readable_q: Vec<String> = readable
        .iter()
        .map(|p| sbpl_quote(p))
        .collect::<io::Result<_>>()?;
    let writable_q: Vec<String> = writable
        .iter()
        .map(|p| sbpl_quote(p))
        .collect::<io::Result<_>>()?;
    let files_q: Vec<String> = files
        .iter()
        .map(|p| sbpl_quote(p))
        .collect::<io::Result<_>>()?;
    let socket_files_q: Vec<String> = socket_files
        .iter()
        .map(|p| sbpl_quote(p))
        .collect::<io::Result<_>>()?;

    let mut ancestors = BTreeSet::<PathBuf>::new();
    let all_paths = std::iter::once(&policy.executable)
        .chain(readable.iter())
        .chain(writable.iter())
        .chain(files.iter())
        .chain(socket_files.iter());
    for path in all_paths {
        for anc in path.ancestors().skip(1) {
            ancestors.insert(anc.to_path_buf());
        }
    }
    for sys in MACOS_RUNTIME_READABLE {
        for anc in Path::new(sys).ancestors().skip(1) {
            ancestors.insert(anc.to_path_buf());
        }
    }

    let needs_link = |prefix: &str| {
        std::iter::once(&policy.executable)
            .chain(readable.iter())
            .chain(writable.iter())
            .chain(files.iter())
            .chain(socket_files.iter())
            .any(|p| p.starts_with(prefix))
    };

    let mut sb = String::with_capacity(2048);
    sb.push_str("(version 1)\n");
    sb.push_str("(deny default)\n");
    if policy.neon_channel {
        sb.push_str("; Neon inference channel worker Seatbelt confinement\n");
    } else {
        sb.push_str("; Supervised child Seatbelt confinement\n");
    }

    // Process, signal, and kernel-info isolation matching Linux Landlock v6 + PID namespace.
    sb.push_str("(allow process-fork)\n");
    sb.push_str("(allow process-info* (target same-sandbox))\n");
    sb.push_str("(allow signal (target same-sandbox))\n");
    sb.push_str("(allow sysctl-read)\n");

    // Standard safe character devices (never allows host filesystem or TTY access).
    sb.push_str("(allow file-read-metadata (literal \"/dev\"))\n");
    for dev in ["/dev/null", "/dev/zero", "/dev/random", "/dev/urandom"] {
        let _ = writeln!(sb, "(allow file-read* (literal \"{dev}\"))");
    }
    sb.push_str("(allow file-write-data (literal \"/dev/null\") (literal \"/dev/zero\"))\n");
    sb.push_str(
        "(allow file-ioctl (literal \"/dev/dtracehelper\") \
         (literal \"/dev/null\") (literal \"/dev/zero\"))\n",
    );
    if policy.wide {
        sb.push_str("(allow file-read* (subpath \"/dev/fd\"))\n");
        sb.push_str("(allow file-write-data (subpath \"/dev/fd\"))\n");
    }

    // Exact ancestor metadata literals for path traversal/getcwd/realpath without exposing siblings.
    for anc in &ancestors {
        let q = sbpl_quote(anc)?;
        let _ = writeln!(sb, "(allow file-read-metadata (literal {q}))");
    }
    // macOS 27 dyld opens "/" at process start and aborts without literal file-read-data on "/";
    // literal-only reveals top-level names without granting read access below "/".
    sb.push_str("(allow file-read-data (literal \"/\"))\n");
    // macOS top-level symlinks (/tmp -> private/tmp, /var -> private/var, /etc -> private/etc):
    // literal-only so symlink resolution works without exposing sibling entries.
    for (private_prefix, link) in [
        ("/private/tmp", "/tmp"),
        ("/private/var", "/var"),
        ("/private/etc", "/etc"),
    ] {
        if needs_link(private_prefix) {
            let _ = writeln!(sb, "(allow file-read* (literal \"{link}\"))");
        }
    }

    // macOS dynamic loader and system runtime libraries (read-only + executable mapping).
    for sys in MACOS_RUNTIME_READABLE {
        let _ = writeln!(sb, "(allow file-read* (subpath \"{sys}\"))");
        let _ = writeln!(sb, "(allow file-map-executable (subpath \"{sys}\"))");
    }
    for sys in MACOS_RUNTIME_EXEC {
        let _ = writeln!(sb, "(allow process-exec (subpath \"{sys}\"))");
    }

    // The child's own pinned executable copy (read + exec, never write).
    let _ = writeln!(sb, "(allow file-read* (literal {exe_q}))");
    let _ = writeln!(sb, "(allow file-map-executable (literal {exe_q}))");
    let _ = writeln!(sb, "(allow process-exec (literal {exe_q}))");

    // Readable folders: read + exec, NEVER write.
    for q in &readable_q {
        let _ = writeln!(sb, "(allow file-read* (subpath {q}))");
        let _ = writeln!(sb, "(allow file-map-executable (subpath {q}))");
        let _ = writeln!(sb, "(allow process-exec (subpath {q}))");
    }

    // Carried single regular files: read + exec, NEVER write.
    for q in &files_q {
        let _ = writeln!(sb, "(allow file-read* (literal {q}))");
        let _ = writeln!(sb, "(allow file-map-executable (literal {q}))");
        let _ = writeln!(sb, "(allow process-exec (literal {q}))");
    }

    // Writable folders (workspace / run_dir / scratch): read + write + exec.
    for q in &writable_q {
        let _ = writeln!(sb, "(allow file-read* (subpath {q}))");
        let _ = writeln!(sb, "(allow file-write* (subpath {q}))");
        let _ = writeln!(sb, "(allow file-map-executable (subpath {q}))");
        let _ = writeln!(sb, "(allow process-exec (subpath {q}))");
    }

    // Network isolation matching Linux Landlock + isolated network namespace:
    // - Always deny all network by default.
    // - With `sockets == true`, admit ONLY local AF_UNIX sockets inside `writable` / carried
    //   `socket_files`, and keep all IPv4/IPv6 network explicitly denied.
    sb.push_str("(deny network*)\n");
    if policy.sockets {
        for q in &writable_q {
            let _ = writeln!(sb, "(allow network-bind (subpath {q}))");
            let _ = writeln!(sb, "(allow network-inbound (subpath {q}))");
            let _ = writeln!(sb, "(allow network-outbound (subpath {q}))");
        }
        for q in &socket_files_q {
            let _ = writeln!(sb, "(allow file-read-metadata (literal {q}))");
            let _ = writeln!(sb, "(allow file-write-data (literal {q}))");
            let _ = writeln!(sb, "(allow network-outbound (literal {q}))");
        }
        sb.push_str("(deny network-bind (local ip))\n");
        sb.push_str("(deny network-inbound (local ip))\n");
        sb.push_str("(deny network-outbound (remote ip))\n");
    }

    Ok(sb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    use SeatbeltProbeKind::{ReadAndWrite, WriteOnly};
    use serde_json::{from_value, json, to_value};

    const RUN: &str = "/private/tmp/run-case/workspace";
    const SCRATCH: &str = "/private/tmp/run-case/scratch";
    const DOOR: &str = "/private/tmp/doors/seat.sock";
    const TOOL: &str = "/private/tmp/tools/helper";

    fn child(read: &[&str], write: &[&str], sockets: bool, external: bool) -> SeatbeltPolicy {
        SeatbeltPolicy::for_child(
            "/private/tmp/sealed-123/build".into(),
            read.iter().map(PathBuf::from).collect(),
            write.iter().map(PathBuf::from).collect(),
            vec![TOOL.into()],
            if external {
                vec![DOOR.into()]
            } else {
                Vec::new()
            },
            sockets || read.contains(&"/"),
            sockets,
        )
    }

    /// Compare the complete write and network grants. A broader rule elsewhere in
    /// the profile would defeat a correct rule for the workspace.
    fn check(policy: SeatbeltPolicy, writable: &[&str], sockets: bool, external: bool) -> String {
        let profile = render_profile(&policy).unwrap();
        assert!(profile.starts_with("(version 1)\n(deny default)\n"));
        for rule in [
            "(deny network*)",
            "(allow signal (target same-sandbox))",
            "(allow process-info* (target same-sandbox))",
            "(allow file-read-data (literal \"/\"))",
            "(allow file-read* (literal \"/dev/urandom\"))",
        ] {
            assert!(profile.contains(rule), "{rule}");
        }
        assert!(!profile.contains("(local unix)"));
        let mut expected = BTreeSet::new();
        for dir in writable {
            let scope = format!("(subpath \"{dir}\")");
            assert!(profile.contains(&format!("(allow file-read* {scope})")));
            expected.insert(format!("(allow file-write* {scope})"));
            if sockets {
                for action in ["bind", "inbound", "outbound"] {
                    expected.insert(format!("(allow network-{action} {scope})"));
                }
            }
        }
        if external {
            expected.insert(format!("(allow network-outbound (literal \"{DOOR}\"))"));
        }
        if sockets {
            for rule in [
                "bind (local ip)",
                "inbound (local ip)",
                "outbound (remote ip)",
            ] {
                assert!(profile.contains(&format!("(deny network-{rule})")));
            }
        }
        let grants = profile
            .lines()
            .filter(|l| l.contains("file-write*") || l.contains("(allow network"));
        assert_eq!(grants.map(str::to_owned).collect::<BTreeSet<_>>(), expected);
        profile
    }

    #[test]
    fn children_and_workers_can_only_write_and_connect_in_their_own_directories() {
        let read = ["/usr", "/bin"];
        let ordinary = check(child(&read, &[RUN], false, false), &[RUN], false, false);
        assert!(ordinary.contains("(allow file-read* (subpath \"/usr\"))"));
        assert!(ordinary.contains(&format!("(allow file-read* (literal \"{TOOL}\"))")));
        assert!(
            ordinary.contains("(allow file-read-metadata (literal \"/private/tmp/run-case\"))")
        );
        let worker = "/private/tmp/nf-a1b2c3d4e5f6";
        let neon = SeatbeltPolicy::for_neon_worker(
            "/private/tmp/sealed-neon/worker".into(),
            read.map(PathBuf::from).into(),
            worker.into(),
        );
        let worker = check(neon, &[worker], true, false);
        let mixed = check(
            child(&read, &[RUN, SCRATCH], true, true),
            &[RUN, SCRATCH],
            true,
            true,
        );
        for profile in [ordinary, worker, mixed] {
            for path in ["/", "/private/tmp", "/private/tmp/run-case"] {
                assert!(!profile.contains(&format!("(allow file-read* (subpath \"{path}\"))")));
            }
        }
        for sockets in [false, true] {
            let work = ["/tmp/work"];
            let root = check(child(&["/"], &work, sockets, false), &work, sockets, false);
            assert!(root.contains("(allow file-read* (subpath \"/\"))"));
        }
    }

    #[test]
    fn only_unproved_fences_carry_a_badge_reason_and_tracking() {
        use UnfencedTracking::*;

        let proved = FenceRecord::proved(SEATBELT_RUN_FENCE).with_tracking(PublicAndResponsible);
        assert_eq!(
            serde_json::to_string(&proved).unwrap(),
            r#"{"fence":"host.fence.macos_seatbelt_run","proved":true}"#
        );
        assert!(proved.is_proved() && !proved.is_unproven());
        assert_eq!(
            (proved.badge(), proved.reason(), proved.tracking()),
            (None, None, None)
        );
        let wire = to_value(&proved).unwrap();
        assert_eq!(from_value::<FenceRecord>(wire.clone()).unwrap(), proved);
        for (field, invalid) in [
            ("tracking", json!("public")),
            ("badge", json!(FENCE_UNPROVEN_BADGE)),
            ("proved", json!(false)),
            ("reason", json!("no sandbox-exec")),
        ] {
            let mut bad = wire.clone();
            bad[field] = invalid;
            assert!(from_value::<FenceRecord>(bad).is_err(), "{field}");
        }

        let reason = "seatbelt unproved";
        let mut unproven = FenceRecord::unproven(SEATBELT_RUN_FENCE, reason);
        assert_eq!(unproven.tracking(), Some(Public));
        for (tracking, label) in [
            (Public, "public"),
            (PublicAndResponsible, "public_and_responsible"),
            (PublicFallbackUnavailable, "public_fallback_unavailable"),
        ] {
            unproven = unproven.with_tracking(tracking);
            assert_eq!(
                unproven,
                FenceRecord::unproven_with_tracking(SEATBELT_RUN_FENCE, reason, tracking)
            );
            assert!(unproven.is_unproven() && !unproven.is_proved());
            assert_eq!(unproven.badge(), Some(&FENCE_UNPROVEN_BADGE));
            assert_eq!(unproven.reason(), Some(reason));
            assert_eq!(unproven.tracking(), Some(tracking));
            let wire = json!({"fence":SEATBELT_RUN_FENCE,"badge":FENCE_UNPROVEN_BADGE,"proved":false,"reason":reason,"tracking":label});
            assert_eq!(to_value(&unproven).unwrap(), wire);
            assert_eq!(from_value::<FenceRecord>(wire.clone()).unwrap(), unproven);
            for missing in ["badge", "reason"] {
                let mut bad = wire.clone();
                bad.as_object_mut().unwrap().remove(missing);
                assert!(from_value::<FenceRecord>(bad).is_err(), "{missing}");
            }
        }
    }

    fn probe_plan(paths: Vec<PathBuf>, read: Vec<PathBuf>, write: Vec<PathBuf>) {
        let inside =
            |path: &Path, roots: &[PathBuf]| roots.iter().any(|root| path.starts_with(root));
        let mut expected = Vec::new();
        for path in &paths {
            if path.is_absolute() && !inside(path, &write) && !expected.contains(&path) {
                expected.push(path);
            }
        }
        assert_eq!(
            choose_canary_base(&paths, &write).as_ref(),
            expected.first().copied()
        );
        expected.sort_by_key(|path| inside(path, &read));
        let plans = plan_seatbelt_probes(&paths, &read, &write);
        assert_eq!(
            plan_seatbelt_probe(&paths, &read, &write).as_ref(),
            plans.first()
        );
        assert_eq!(plans.len(), expected.len());
        for (plan, path) in plans.iter().zip(expected) {
            let readable = inside(path, &read);
            assert_eq!(plan.base(), path);
            assert_eq!(plan.kind(), if readable { WriteOnly } else { ReadAndWrite });
            assert!(plan.proves_write_denial());
            assert_ne!(plan.proves_read_denial(), readable);
        }
    }

    #[test]
    fn probes_prioritize_full_denial_outside_admitted_paths() {
        let tmp = "/private/var/folders/ab/cd/T";
        let candidates = [
            "relative/tmp",
            tmp,
            "/private/var/tmp",
            "/private/tmp",
            "/private/tmp2",
            tmp,
        ];
        let admitted = [
            "/",
            "/private/var",
            "/private/tmp",
            tmp,
            "/private/var/folders/ab",
            RUN,
        ];
        for read in admitted {
            for write in admitted {
                probe_plan(
                    candidates.map(PathBuf::from).into(),
                    vec![read.into()],
                    vec![write.into()],
                );
            }
        }
        probe_plan(
            candidates.map(PathBuf::from).into(),
            vec![],
            vec![Path::new(tmp).join("seat-scratch")],
        );
    }

    proptest! {
        #[test]
        fn sbpl_quote_round_trips_the_path_or_rejects_it(segment in "[a-zA-Z0-9._\"\\\\ -]{1,32}") {
            let absolute = format!("/private/tmp/{segment}");
            let quoted = sbpl_quote(Path::new(&absolute)).unwrap();
            prop_assert_eq!(
                serde_json::from_str::<String>(&quoted).unwrap(),
                absolute.as_str()
            );
            let relative = format!("relative/{segment}");
            prop_assert!(sbpl_quote(Path::new(&relative)).is_err());
            for invalid in ['\r', '\n', '\0'] {
                let path = format!("{absolute}{invalid}(allow default)");
                prop_assert!(sbpl_quote(Path::new(&path)).is_err());
            }
        }

        #[test]
        fn outside_canary_dir_never_receives_read_or_write_rules(
            workspace in "[a-z0-9]{3,12}",canary in "[a-z0-9]{3,12}",sockets in any::<bool>()
        ) {
            prop_assume!(workspace != canary);
            let root = "/private/tmp/case";
            let directory = format!("{root}/{workspace}");
            let dirs = [directory.as_str()];
            let profile = check(
                child(&["/usr"], &dirs, sockets, false),
                &dirs,
                sockets,
                false,
            );
            let outside = format!("{root}/{canary}\"");
            prop_assert!(!profile.contains(&outside));
            prop_assert!(!profile.contains("(allow file-read* (subpath \"/private/tmp/case\"))"));
        }

        #[test]
        fn plan_seatbelt_probes_enforces_denial_invariants(
            candidates in prop::collection::vec("[a-z0-9]{1,8}(/[a-z0-9]{1,8}){0,2}",1..6),
            readable in prop::collection::vec("[a-z0-9]{1,8}(/[a-z0-9]{1,8}){0,2}",0..6),
            writable in prop::collection::vec("[a-z0-9]{1,8}(/[a-z0-9]{1,8}){0,5}",0..6),
            read_root in any::<bool>(),write_root in any::<bool>()
        ) {
            let paths = |names: Vec<String>, root: bool| {
                let mut paths: Vec<_> = names
                    .into_iter()
                    .map(|n| Path::new("/private").join(n))
                    .collect();
                if root {
                    paths.push("/".into());
                }
                paths
            };
            let candidates = paths(candidates, false);
            let readable = paths(readable, read_root);
            let writable = paths(writable, write_root);
            probe_plan(candidates.clone(), writable.clone(), readable.clone());
            probe_plan(candidates, readable, writable);
        }
    }
}
