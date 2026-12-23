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

    pub fn proves_write_denial(&self) -> bool {
        match self.kind {
            SeatbeltProbeKind::ReadAndWrite | SeatbeltProbeKind::WriteOnly => true,
        }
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

    #[test]
    fn ordinary_resident_child_seatbelt_profile_enforces_workspace_and_denies_network() {
        let policy = SeatbeltPolicy::for_child(
            PathBuf::from("/private/tmp/sealed-123/build"),
            vec![PathBuf::from("/usr"), PathBuf::from("/bin")],
            vec![PathBuf::from("/private/tmp/run-case/workspace")],
            vec![PathBuf::from("/private/tmp/tools/helper")],
            Vec::new(),
            false,
            false,
        );
        let profile = render_profile(&policy).expect("profile renders");
        assert!(profile.starts_with("(version 1)\n(deny default)\n"));
        assert!(profile.contains("(allow signal (target same-sandbox))"));
        assert!(
            profile.contains("(allow file-read* (subpath \"/private/tmp/run-case/workspace\"))")
        );
        assert!(
            profile.contains("(allow file-write* (subpath \"/private/tmp/run-case/workspace\"))")
        );
        assert!(profile.contains("(allow file-read* (subpath \"/usr\"))"));
        assert!(
            !profile.contains("(allow file-write* (subpath \"/usr\"))"),
            "readable folders must stay read-only"
        );
        assert!(profile.contains("(allow file-read* (literal \"/private/tmp/tools/helper\"))"));
        assert!(!profile.contains("(allow file-write* (literal \"/private/tmp/tools/helper\"))"));
        assert!(
            !profile.contains("(allow file-read* (subpath \"/private/tmp/run-case\"))"),
            "parent folder of workspace must not get recursive read"
        );
        assert!(
            profile.contains("(allow file-read-metadata (literal \"/private/tmp/run-case\"))"),
            "parent folder gets metadata literal only for traversal"
        );
        assert!(
            profile.contains("(allow file-read-data (literal \"/\"))"),
            "macOS 27 dyld needs literal file-read-data on root without recursive read"
        );
        assert!(
            !profile.contains("(allow file-read* (subpath \"/\"))"),
            "root must never receive recursive read access"
        );
        assert!(profile.contains("(deny network*)"));
        assert!(!profile.contains("(allow network-"));
    }

    #[test]
    fn neon_channel_worker_seatbelt_profile_allows_run_dir_unix_socket_and_denies_ip() {
        let policy = SeatbeltPolicy::for_neon_worker(
            PathBuf::from("/private/tmp/sealed-neon/worker"),
            vec![PathBuf::from("/usr"), PathBuf::from("/bin")],
            PathBuf::from("/private/tmp/nf-a1b2c3d4e5f6"),
        );
        let profile = render_profile(&policy).expect("neon profile renders");
        assert!(profile.contains("(version 1)\n(deny default)\n"));
        assert!(profile.contains("(allow file-read* (literal \"/dev/urandom\")"));
        assert!(profile.contains("(allow file-read* (subpath \"/private/tmp/nf-a1b2c3d4e5f6\"))"));
        assert!(profile.contains("(allow file-write* (subpath \"/private/tmp/nf-a1b2c3d4e5f6\"))"));
        assert!(
            profile.contains("(allow network-bind (subpath \"/private/tmp/nf-a1b2c3d4e5f6\"))")
        );
        assert!(
            profile.contains("(allow network-inbound (subpath \"/private/tmp/nf-a1b2c3d4e5f6\"))")
        );
        assert!(
            profile.contains("(allow network-outbound (subpath \"/private/tmp/nf-a1b2c3d4e5f6\"))")
        );
        assert!(
            !profile.contains("(local unix)"),
            "invalid SBPL (local unix) must never be emitted"
        );
        assert!(profile.contains("(deny network-bind (local ip))"));
        assert!(profile.contains("(deny network-inbound (local ip))"));
        assert!(profile.contains("(deny network-outbound (remote ip))"));
        assert!(!profile.contains("(allow file-read* (subpath \"/private/tmp\"))"));
        assert!(!profile.contains("(allow file-write* (subpath \"/private/tmp\"))"));
    }

    #[test]
    fn sockets_enabled_profile_scopes_network_inbound_to_each_writable_dir_and_denies_ip() {
        let policy = SeatbeltPolicy::for_child(
            PathBuf::from("/private/tmp/sealed-carry/build"),
            vec![PathBuf::from("/usr"), PathBuf::from("/bin")],
            vec![
                PathBuf::from("/private/tmp/run-case/workspace"),
                PathBuf::from("/private/tmp/run-case/scratch"),
            ],
            Vec::new(),
            vec![PathBuf::from("/private/tmp/doors/seat.sock")],
            true,
            true,
        );
        let profile = render_profile(&policy).expect("sockets profile renders");
        for dir in [
            "/private/tmp/run-case/workspace",
            "/private/tmp/run-case/scratch",
        ] {
            assert!(profile.contains(&format!("(allow network-bind (subpath \"{dir}\"))")));
            assert!(profile.contains(&format!("(allow network-inbound (subpath \"{dir}\"))")));
            assert!(profile.contains(&format!("(allow network-outbound (subpath \"{dir}\"))")));
        }
        assert!(
            profile.contains("(allow network-outbound (literal \"/private/tmp/doors/seat.sock\"))")
        );
        assert!(
            !profile.contains("(allow network-bind (literal \"/private/tmp/doors/seat.sock\"))")
        );
        assert!(
            !profile.contains("(allow network-inbound (literal \"/private/tmp/doors/seat.sock\"))")
        );
        assert!(
            !profile.contains("(local unix)"),
            "invalid SBPL (local unix) must never be emitted"
        );
        assert!(profile.contains("(deny network*)"));
        assert!(profile.contains("(deny network-bind (local ip))"));
        assert!(profile.contains("(deny network-inbound (local ip))"));
        assert!(profile.contains("(deny network-outbound (remote ip))"));
    }

    #[test]
    fn unproven_fence_badge_is_enforced_by_type_and_visible_in_json() {
        let proved = FenceRecord::proved(SEATBELT_RUN_FENCE);
        assert!(proved.is_proved());
        assert!(!proved.is_unproven());
        assert_eq!(proved.badge(), None);
        assert_eq!(proved.reason(), None);
        let proved_json = serde_json::to_value(&proved).expect("serialize proved");
        assert_eq!(proved_json["proved"], true);
        assert!(proved_json.get("badge").is_none());
        assert_eq!(
            serde_json::from_value::<FenceRecord>(proved_json).expect("roundtrip proved"),
            proved
        );

        let unproven = FenceRecord::unproven(SEATBELT_RUN_FENCE, "sandbox-exec unavailable");
        assert!(!unproven.is_proved());
        assert!(unproven.is_unproven());
        assert_eq!(unproven.badge(), Some(&FENCE_UNPROVEN_BADGE));
        assert_eq!(unproven.reason(), Some("sandbox-exec unavailable"));
        let unproven_json = serde_json::to_value(&unproven).expect("serialize unproven");
        assert_eq!(unproven_json["proved"], false);
        assert_eq!(unproven_json["badge"], FENCE_UNPROVEN_BADGE.as_str());
        assert_eq!(unproven_json["reason"], "sandbox-exec unavailable");
        assert_eq!(
            serde_json::from_value::<FenceRecord>(unproven_json).expect("roundtrip unproven"),
            unproven
        );

        // Deserializing an unproven record without its visible badge is rejected.
        let missing_badge = serde_json::json!({
            "fence": SEATBELT_RUN_FENCE.as_str(),
            "proved": false,
            "reason": "no sandbox-exec"
        });
        assert!(serde_json::from_value::<FenceRecord>(missing_badge).is_err());

        // Deserializing a proved record claiming an unproven badge is rejected.
        let contradictory = serde_json::json!({
            "fence": SEATBELT_RUN_FENCE.as_str(),
            "proved": true,
            "badge": FENCE_UNPROVEN_BADGE.as_str()
        });
        assert!(serde_json::from_value::<FenceRecord>(contradictory).is_err());
    }

    #[test]
    fn fenced_record_is_byte_for_byte_unchanged_and_unfenced_record_names_all_three_tracking_states()
     {
        let proved = FenceRecord::proved(SEATBELT_RUN_FENCE)
            .with_tracking(UnfencedTracking::PublicAndResponsible);
        assert!(proved.is_proved());
        assert_eq!(proved.tracking(), None);
        let proved_bytes = serde_json::to_string(&proved).expect("serialize proved");
        assert_eq!(
            proved_bytes, r#"{"fence":"host.fence.macos_seatbelt_run","proved":true}"#,
            "proved FenceRecord JSON must stay byte-for-byte identical with no tracking field"
        );

        let proved_with_tracking = serde_json::json!({
            "fence": SEATBELT_RUN_FENCE.as_str(),
            "proved": true,
            "tracking": "public"
        });
        assert!(serde_json::from_value::<FenceRecord>(proved_with_tracking).is_err());

        for (tracking, expected_str) in [
            (UnfencedTracking::Public, "public"),
            (
                UnfencedTracking::PublicAndResponsible,
                "public_and_responsible",
            ),
            (
                UnfencedTracking::PublicFallbackUnavailable,
                "public_fallback_unavailable",
            ),
        ] {
            let rec = FenceRecord::unproven_with_tracking(
                SEATBELT_RUN_FENCE,
                "seatbelt unproved",
                tracking,
            );
            assert_eq!(rec.tracking(), Some(tracking));
            let val = serde_json::to_value(&rec).expect("serialize unproven");
            assert_eq!(val["tracking"], expected_str);
            assert_eq!(
                serde_json::from_value::<FenceRecord>(val).expect("roundtrip unproven"),
                rec
            );
        }
    }

    #[test]
    fn choose_canary_base_skips_admitted_tmpdir_and_ancestors() {
        let tmpdir = PathBuf::from("/private/var/folders/ab/cd/T");
        let candidates = vec![
            tmpdir.clone(),
            PathBuf::from("/private/var/tmp"),
            PathBuf::from("/private/tmp"),
        ];

        // When TMPDIR itself is admitted (e.g. as scratch), select an outside temp base.
        assert_eq!(
            choose_canary_base(&candidates, &[tmpdir.clone()]),
            Some(PathBuf::from("/private/var/tmp"))
        );

        // When an ancestor of TMPDIR is admitted, TMPDIR is inside it and must be skipped.
        assert_eq!(
            choose_canary_base(&candidates, &[PathBuf::from("/private/var/folders/ab")]),
            Some(PathBuf::from("/private/var/tmp"))
        );

        // When only a subdirectory inside TMPDIR is admitted, TMPDIR remains usable because
        // ancestor directories only receive literal file-read-metadata in SBPL.
        assert_eq!(
            choose_canary_base(&candidates, &[tmpdir.join("seat-scratch")]),
            Some(tmpdir.clone())
        );

        // Component boundary: admitting `/private/tmp` does not skip `/private/tmp2`.
        assert_eq!(
            choose_canary_base(
                &[
                    PathBuf::from("/private/tmp"),
                    PathBuf::from("/private/tmp2")
                ],
                &[PathBuf::from("/private/tmp")],
            ),
            Some(PathBuf::from("/private/tmp2"))
        );

        // Relative candidates are ignored, and admitting `/` leaves no valid outside base.
        assert_eq!(
            choose_canary_base(
                &[PathBuf::from("relative/tmp"), PathBuf::from("/private/tmp")],
                &[],
            ),
            Some(PathBuf::from("/private/tmp"))
        );
        assert_eq!(choose_canary_base(&candidates, &[PathBuf::from("/")]), None);
    }

    #[test]
    fn readable_root_profile_allows_read_root_while_denying_outside_writes_and_network() {
        let policy = SeatbeltPolicy::for_child(
            PathBuf::from("/private/tmp/sealed-123/build"),
            vec![PathBuf::from("/")],
            vec![PathBuf::from("/tmp/work")],
            Vec::new(),
            Vec::new(),
            true,
            false,
        );
        let profile = render_profile(&policy).expect("read-root profile renders");
        assert!(profile.starts_with("(version 1)\n(deny default)\n"));
        assert!(profile.contains("(allow file-read* (subpath \"/\"))"));
        assert!(profile.contains("(allow file-write* (subpath \"/tmp/work\"))"));
        assert!(
            !profile.contains("(allow file-write* (subpath \"/\"))"),
            "read:/ must never grant write on /"
        );
        assert!(
            !profile.contains("(allow file-write* (subpath \"/tmp\"))"),
            "parent of writable dir must never receive file-write*"
        );
        let write_star_lines: Vec<&str> = profile
            .lines()
            .filter(|line| line.contains("file-write*"))
            .collect();
        assert_eq!(
            write_star_lines,
            vec!["(allow file-write* (subpath \"/tmp/work\"))"],
            "only admitted writable directories may receive file-write*"
        );
        assert!(profile.contains("(deny network*)"));
        assert!(!profile.contains("(allow network-"));
        assert!(profile.contains("(allow signal (target same-sandbox))"));
        assert!(profile.contains("(allow process-info* (target same-sandbox))"));

        let with_sockets = SeatbeltPolicy::for_child(
            PathBuf::from("/private/tmp/sealed-123/build"),
            vec![PathBuf::from("/")],
            vec![PathBuf::from("/tmp/work")],
            Vec::new(),
            Vec::new(),
            true,
            true,
        );
        let sock_profile =
            render_profile(&with_sockets).expect("read-root sockets profile renders");
        assert!(sock_profile.contains("(allow network-bind (subpath \"/tmp/work\"))"));
        assert!(!sock_profile.contains("(allow network-bind (subpath \"/\"))"));
        assert!(sock_profile.contains("(deny network-bind (local ip))"));
        assert!(sock_profile.contains("(deny network-inbound (local ip))"));
        assert!(sock_profile.contains("(deny network-outbound (remote ip))"));
    }

    #[test]
    fn seatbelt_probe_plan_selects_read_write_or_write_only_and_fails_closed() {
        let tmpdir = PathBuf::from("/private/var/folders/ab/cd/T");
        let candidates = vec![
            tmpdir.clone(),
            PathBuf::from("/private/var/tmp"),
            PathBuf::from("/private/tmp"),
        ];
        let writable = vec![PathBuf::from("/private/tmp/work")];

        // Case 1 (normal): base exists outside both readable and writable -> ReadAndWrite.
        let normal_readable = vec![PathBuf::from("/bin"), PathBuf::from("/usr")];
        let normal_all: Vec<PathBuf> = normal_readable
            .iter()
            .chain(writable.iter())
            .cloned()
            .collect();
        assert_eq!(
            choose_canary_base(&candidates, &normal_all),
            Some(tmpdir.clone())
        );
        let normal_plan =
            plan_seatbelt_probe(&candidates, &normal_readable, &writable).expect("normal plan");
        assert_eq!(normal_plan.base(), tmpdir.as_path());
        assert_eq!(normal_plan.kind(), SeatbeltProbeKind::ReadAndWrite);
        assert!(normal_plan.proves_read_denial());
        assert!(normal_plan.proves_write_denial());

        // Case 2 (`--admit read:/`): full `allowed` leaves no base, while `writable` leaves a
        // write-denial canary base -> WriteOnly.
        let read_root = vec![
            PathBuf::from("/"),
            PathBuf::from("/bin"),
            PathBuf::from("/usr"),
        ];
        let read_root_all: Vec<PathBuf> =
            read_root.iter().chain(writable.iter()).cloned().collect();
        assert_eq!(choose_canary_base(&candidates, &read_root_all), None);
        assert_eq!(
            choose_canary_base(&candidates, &writable),
            Some(tmpdir.clone())
        );
        let write_plan =
            plan_seatbelt_probe(&candidates, &read_root, &writable).expect("write-only plan");
        assert_eq!(write_plan.base(), tmpdir.as_path());
        assert_eq!(write_plan.kind(), SeatbeltProbeKind::WriteOnly);
        assert!(!write_plan.proves_read_denial());
        assert!(write_plan.proves_write_denial());

        // When TMPDIR itself is also writable under `--admit read:/`, skip TMPDIR and choose the
        // next temp dir outside writable.
        let writable_with_tmpdir = vec![PathBuf::from("/private/tmp/work"), tmpdir.clone()];
        let next_write_plan = plan_seatbelt_probe(&candidates, &read_root, &writable_with_tmpdir)
            .expect("fallback write-only plan");
        assert_eq!(next_write_plan.base(), Path::new("/private/var/tmp"));
        assert_eq!(next_write_plan.kind(), SeatbeltProbeKind::WriteOnly);

        // Partial read admission (TMPDIR readable, others not): ReadAndWrite bases are tried before
        // falling back to WriteOnly on TMPDIR.
        let partial_plans = plan_seatbelt_probes(&candidates, &[tmpdir.clone()], &writable);
        assert_eq!(
            partial_plans
                .iter()
                .map(|p| (p.base(), p.kind()))
                .collect::<Vec<_>>(),
            vec![
                (
                    Path::new("/private/var/tmp"),
                    SeatbeltProbeKind::ReadAndWrite
                ),
                (Path::new("/private/tmp"), SeatbeltProbeKind::ReadAndWrite),
                (tmpdir.as_path(), SeatbeltProbeKind::WriteOnly),
            ]
        );

        // Case 3 (fail closed): writable covers `/` or every candidate temp dir -> None.
        assert_eq!(
            plan_seatbelt_probe(&candidates, &read_root, &[PathBuf::from("/")]),
            None
        );
        assert!(
            plan_seatbelt_probes(
                &candidates,
                &normal_readable,
                &[PathBuf::from("/private/var"), PathBuf::from("/private/tmp")],
            )
            .is_empty()
        );
    }

    proptest! {
        #[test]
        fn sbpl_quote_rejects_relative_and_control_bytes_and_escapes_valid_paths(
            segment in "[a-zA-Z0-9._\"\\\\ -]{1,32}",
        ) {
            let abs = PathBuf::from(format!("/private/tmp/{segment}"));
            let quoted = sbpl_quote(&abs).expect("valid absolute path quotes");
            prop_assert!(quoted.starts_with('"') && quoted.ends_with('"'));
            let clean = !quoted.contains('\n')
                && !quoted.contains('\r')
                && !quoted.contains('\0');
            prop_assert!(clean);

            let rel = PathBuf::from(format!("relative/{segment}"));
            prop_assert!(sbpl_quote(&rel).is_err());

            let with_nl = PathBuf::from(format!("/private/tmp/{segment}\n(allow default)"));
            prop_assert!(sbpl_quote(&with_nl).is_err());
        }

        #[test]
        fn outside_canary_dir_never_receives_read_or_write_rules(
            ws_name in "[a-z0-9]{3,12}",
            canary_name in "[a-z0-9]{3,12}",
            sockets in any::<bool>(),
        ) {
            prop_assume!(ws_name != canary_name);
            let root = PathBuf::from("/private/tmp/case");
            let ws = root.join(&ws_name);
            let canary_dir = root.join(&canary_name);
            let policy = SeatbeltPolicy::for_child(
                PathBuf::from("/private/tmp/sealed/bin"),
                vec![PathBuf::from("/usr")],
                vec![ws.clone()],
                Vec::new(),
                Vec::new(),
                sockets,
                sockets,
            );
            let profile = render_profile(&policy).expect("profile renders");
            let canary_q = sbpl_quote(&canary_dir).unwrap();
            let ws_q = sbpl_quote(&ws).unwrap();
            let expected = format!("(allow file-write* (subpath {ws_q}))");
            prop_assert!(profile.contains(&expected));
            prop_assert!(!profile.contains(&canary_q));
            prop_assert!(!profile.contains("(allow file-read* (subpath \"/private/tmp/case\"))"));
            prop_assert!(!profile.contains("(allow file-write* (subpath \"/private/tmp/case\"))"));
            prop_assert!(!profile.contains("(local unix)"));
            if sockets {
                let expected_inbound = format!("(allow network-inbound (subpath {ws_q}))");
                prop_assert!(profile.contains(&expected_inbound));
                prop_assert!(profile.contains("(deny network-bind (local ip))"));
                prop_assert!(profile.contains("(deny network-inbound (local ip))"));
                prop_assert!(profile.contains("(deny network-outbound (remote ip))"));
            }
        }

        #[test]
        fn choose_canary_base_never_returns_path_inside_allowed(
            cand_names in prop::collection::vec("[a-z0-9]{1,8}(/[a-z0-9]{1,8}){0,2}", 1..6),
            allow_names in prop::collection::vec("[a-z0-9]{1,8}(/[a-z0-9]{1,8}){0,2}", 0..6),
        ) {
            let candidates: Vec<PathBuf> = cand_names
                .iter()
                .map(|s| PathBuf::from(format!("/private/{s}")))
                .collect();
            let allowed: Vec<PathBuf> = allow_names
                .iter()
                .map(|s| PathBuf::from(format!("/private/{s}")))
                .collect();
            let chosen = choose_canary_base(&candidates, &allowed);
            let is_outside = |p: &Path| !allowed.iter().any(|a| p.starts_with(a));
            match chosen {
                Some(ref base) => {
                    prop_assert!(base.is_absolute());
                    prop_assert!(is_outside(base));
                    let pos = candidates
                        .iter()
                        .position(|c| c == base)
                        .expect("chosen from candidates");
                    prop_assert!(candidates[..pos].iter().all(|c| !is_outside(c)));
                }
                None => {
                    prop_assert!(candidates.iter().all(|c| !is_outside(c)));
                }
            }
        }

        #[test]
        fn plan_seatbelt_probes_enforces_denial_invariants(
            cand_names in prop::collection::vec("[a-z0-9]{1,8}(/[a-z0-9]{1,8}){0,2}", 1..6),
            read_names in prop::collection::vec("[a-z0-9]{1,8}(/[a-z0-9]{1,8}){0,2}", 0..5),
            write_names in prop::collection::vec("[a-z0-9]{1,8}(/[a-z0-9]{1,8}){0,5}", 0..5),
            read_root in any::<bool>(),
            write_root in any::<bool>(),
        ) {
            let candidates: Vec<PathBuf> = cand_names
                .iter()
                .map(|s| PathBuf::from(format!("/private/{s}")))
                .collect();
            let mut read_allowed: Vec<PathBuf> = read_names
                .iter()
                .map(|s| PathBuf::from(format!("/private/{s}")))
                .collect();
            if read_root {
                read_allowed.push(PathBuf::from("/"));
            }
            let mut write_allowed: Vec<PathBuf> = write_names
                .iter()
                .map(|s| PathBuf::from(format!("/private/{s}")))
                .collect();
            if write_root {
                write_allowed.push(PathBuf::from("/"));
            }

            let plans = plan_seatbelt_probes(&candidates, &read_allowed, &write_allowed);
            let outside_read = |p: &Path| !read_allowed.iter().any(|a| p.starts_with(a));
            let outside_write = |p: &Path| !write_allowed.iter().any(|a| p.starts_with(a));

            let mut saw_write_only = false;
            for plan in &plans {
                prop_assert!(plan.base().is_absolute());
                prop_assert!(outside_write(plan.base()));
                prop_assert!(plan.proves_write_denial());
                match plan.kind() {
                    SeatbeltProbeKind::ReadAndWrite => {
                        prop_assert!(!saw_write_only);
                        prop_assert!(outside_read(plan.base()));
                        prop_assert!(plan.proves_read_denial());
                    }
                    SeatbeltProbeKind::WriteOnly => {
                        saw_write_only = true;
                        prop_assert!(!outside_read(plan.base()));
                        prop_assert!(!plan.proves_read_denial());
                    }
                }
            }

            let any_rw = candidates.iter().any(|c| outside_read(c) && outside_write(c));
            let any_w = candidates.iter().any(|c| outside_write(c));
            let chosen = plan_seatbelt_probe(&candidates, &read_allowed, &write_allowed);
            if any_rw {
                prop_assert_eq!(chosen.map(|p| p.kind()), Some(SeatbeltProbeKind::ReadAndWrite));
            } else if any_w {
                prop_assert_eq!(chosen.map(|p| p.kind()), Some(SeatbeltProbeKind::WriteOnly));
            } else {
                prop_assert_eq!(chosen, None);
                prop_assert!(plans.is_empty());
            }
        }
    }
}
