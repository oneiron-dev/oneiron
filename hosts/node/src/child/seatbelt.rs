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

/// Type-enforced posture of a child's fence: an unproven run always carries
/// [`FENCE_UNPROVEN_BADGE`] and a non-empty reason; a proved run never carries an unproven badge.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FencePosture {
    Proved,
    Unproven { badge: Name, reason: String },
}

/// Visible record of the fence posture a child or Neon worker ran under.
///
/// Structural invariant (enforced by constructors and deserialization):
/// - `proved() == true` iff `badge() == None` and `reason() == None`
/// - `proved() == false` iff `badge() == Some(&FENCE_UNPROVEN_BADGE)` and `reason().is_some()`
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
    /// visible [`FENCE_UNPROVEN_BADGE`] marker and non-empty reason.
    pub fn unproven(fence: Name, reason: impl Into<String>) -> Self {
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
            },
        }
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
}

#[derive(Serialize, Deserialize)]
struct FenceRecordWire {
    fence: Name,
    proved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    badge: Option<Name>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

impl Serialize for FenceRecord {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        FenceRecordWire {
            fence: self.fence.clone(),
            proved: self.is_proved(),
            badge: self.badge().cloned(),
            reason: self.reason().map(str::to_string),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for FenceRecord {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let wire = FenceRecordWire::deserialize(deserializer)?;
        if wire.proved {
            if wire.badge.is_some() || wire.reason.is_some() {
                return Err(D::Error::custom(
                    "proved FenceRecord must not carry unproven badge or reason",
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
            Ok(FenceRecord {
                fence: wire.fence,
                posture: FencePosture::Unproven { badge, reason },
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

/// Selects the first candidate directory that is neither equal to nor inside any path in
/// `allowed`.
///
/// Used by macOS Seatbelt probing so the probe canary file is always created outside every
/// admitted readable, writable, or carried path (for example when `TMPDIR` itself is admitted as
/// scratch).
pub fn choose_canary_base(candidates: &[PathBuf], allowed: &[PathBuf]) -> Option<PathBuf> {
    candidates
        .iter()
        .find(|cand| cand.is_absolute() && !allowed.iter().any(|allow| cand.starts_with(allow)))
        .cloned()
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
    }
}
