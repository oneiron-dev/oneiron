//! The production [`Backend`]: the host's own service manager, systemd's system instance, holds
//! the unit, its bounds, its walls, its cutoff and its recorder, so none of them needs an engine
//! process once `arm` returned. It is driven by `systemd-run`, `systemctl` and `busctl`; the
//! caller needs the right to manage system units (README.md says the prerequisites).
//!
//! - `isolate`: the host side of the walls (a separate account; a scratch of that account alone,
//!   on a filesystem no larger than the disk bound; one its caller made for the job is given to
//!   the account), then the slice `<unit>.slice` with the memory, swap, task and device bounds of
//!   the whole tree.
//! - `arm`: the recorder and cutoff scripts in the recorder directory; the service
//!   `<unit>.service` in that slice, defined but held (its path unit waits for a file nobody
//!   writes), with every wall, its stop sequence and the recorder as its privileged stop-post
//!   command; then the timer `<unit>-cutoff.timer`, whose service stops the unit before `term`.
//! - `exec`: starts the held service, so the entry's first instruction runs inside every wall.
//! - `observe`: the manager's state of the service and of its cutoff, and the slice's cgroup.
//! - `disarm`: stops the path unit, the timer, the held service and the slice, one call each,
//!   then looks at each.
//!
//! A command that fails gives back what it said ([`Failed`]): its command line, but for the words
//! of the job's own program, its exit status and its standard error, each bounded by
//! [`crate::SAID_BYTES`]. A failed `isolate`, `arm` or `exec` says so with [`Error::Failed`]; an
//! `arm` that failed first takes back what it made, so nothing of the unit can start without its
//! cutoff. `exec` answers [`Error::Unknown`] only when the manager cannot say whether the service
//! started: `observe` decides then.
//!
//! The stop sequence: TERM to every process of the unit, KILL after the grace less three
//! margins, the manager waiting for the cgroup to empty, then the recorder. The service counts
//! as running while any process of its cgroup lives (`ExitType=cgroup`): the end is the whole
//! tree empty, not the exit of its first process.

use crate::check::device_path;
use crate::{Backend, Bounds, Cause, End, Error, Failed, Linux, Observation, Plan, Request};
use core_pack_api::base::{Id, hex};
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, lchown};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const SYSTEMD: &str = "org.freedesktop.systemd1";

/// The node of one of NVIDIA's cards is this and the card's minor number.
const CARD: &str = "/dev/nvidia";
/// The control nodes of their driver, one of each on a machine whatever the number of its cards.
const CARD_CONTROL: [&str; 2] = ["/dev/nvidiactl", "/dev/nvidia-uvm"];

/// Host socket directories and files closed by `InaccessiblePaths=-<path>` when a unit names a
/// card and therefore allows `AF_UNIX`. `PrivateNetwork=yes` already hides abstract sockets; this
/// closes socket files visible in the mount namespace on stock Arch and Debian hosts. Left open:
/// `/run/nvidia-persistenced` (the driver's own folder; any other unknown socket the driver may
/// need under `/run` is likewise left open until the next card proof tells) and `/run/udev/data`
/// (only `/run/udev/control` is closed).
const HOST_SOCKET_PATHS: &[&str] = &[
    "/run/dbus",
    "/run/systemd",
    "/run/user",
    "/var/run/dbus",
    "/dev/log",
    "/run/udev/control",
    "/run/uuidd",
    "/run/nscd",
    "/run/acpid.socket",
    "/run/rpcbind.sock",
    "/run/lvm",
    "/run/avahi-daemon",
    "/run/cups",
    "/run/pcscd",
    "/run/chrony",
    "/run/dhcpcd",
    "/run/dhcpcd.sock",
    "/run/dhcpcd.unpriv.sock",
    "/run/NetworkManager",
    "/run/wpa_supplicant",
    "/run/irqbalance",
    "/run/seatd.sock",
    "/run/gssproxy.sock",
    "/run/mcelog-client",
    "/run/docker.sock",
    "/run/docker",
    "/run/containerd",
    "/run/podman",
    "/run/libvirt",
    "/run/snapd.socket",
    "/run/snapd-snap.socket",
    "/run/tailscale",
    "/run/postgresql",
    "/run/mysqld",
    "/run/redis",
    "/run/samba",
    "/run/openldap",
    "/run/slapd",
    "/run/fail2ban",
    "/run/dovecot",
    "/run/clamav",
    "/run/php",
    "/run/php-fpm",
    "/run/supervisord.sock",
    "/run/supervisor.sock",
];

/// Run by the manager, privileged, after the unit's stop sequence: writes the release evidence
/// once. Its first line is the unit's invocation id, padded to an id; then the facts it saw.
const RECORDER: &str = r#"set -eu
dir=$1
unit=$2
next="$dir/.$unit.release.$$"
umask 022
{
  printf '01%s00000000000000000000000000000000\n' "$INVOCATION_ID"
  printf 'result %s\ncode %s\nstatus %s\nrecorded_ms %s\n' \
    "${SERVICE_RESULT-}" "${EXIT_CODE-}" "${EXIT_STATUS-}" "$(date +%s%3N)"
} >"$next"
sync "$next"
ln "$next" "$dir/$unit.release" 2>/dev/null || true
rm -f "$next"
sync "$dir"
"#;

/// Run by the manager when the cutoff timer elapses: notes the moment, then stops the unit.
const CUTOFF: &str = r#"set -eu
dir=$1
unit=$2
next="$dir/.$unit.cutoff.$$"
umask 022
date +%s%3N >"$next"
sync "$next"
ln "$next" "$dir/$unit.cutoff" 2>/dev/null || true
rm -f "$next"
exec systemctl stop "$unit.service"
"#;

impl Backend for Linux {
    fn isolate(&self, plan: &Plan) -> Result<(), Error> {
        let request = &plan.request;
        let uid = account_uid(&request.account)?;
        given_to(&request.scratch, uid)?;
        let scratch = fs::symlink_metadata(&request.scratch).map_err(|_| Error::Isolation)?;
        let private = scratch.is_dir() && scratch.uid() == uid && scratch.mode() & 0o007 == 0;
        let named = readable(request)
            .chain([request.scratch.clone()])
            .chain(nodes(&request.bounds))
            .all(|path| safe(&path));
        if !private || !named || disk(&request.scratch)? > request.bounds.disk_bytes {
            return Err(Error::Isolation);
        }
        slice(plan)
    }

    /// Every step that fails says why. What the steps before it made is taken back first.
    fn arm(&self, plan: &Plan, recorder: &Path) -> Result<(), Error> {
        let armed = arming(plan, recorder);
        if armed.is_err() {
            // Asked again, `JobControl` takes it back all the same; a caller that does not is
            // left nothing that could start without its cutoff.
            let _ = self.disarm(plan);
        }
        armed.map_err(Error::Failed)
    }

    /// A start the manager refused, of a service it says is not running, never ran the entry:
    /// what the manager said is the answer. A start it cannot say more of is for `observe`.
    fn exec(&self, plan: &Plan) -> Result<(), Error> {
        let service = format!("{}.service", plan.unit);
        let Err(failed) = run("systemctl", &words(["start", &service])) else {
            return Ok(());
        };
        let state = show(&service, "ActiveState").unwrap_or_default();
        let still = state.get("ActiveState").map(String::as_str);
        if failed.status.is_some() && matches!(still, Some("inactive" | "failed")) {
            Err(Error::Failed(failed))
        } else {
            Err(Error::Unknown)
        }
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, Error> {
        let service = format!("{}.service", plan.unit);
        let shown = "LoadState,ActiveState,Result,InvocationID,ExecMainCode,ExecMainStatus";
        let state = show(&service, shown)?;
        let field = |name: &str| state.get(name).map_or("", String::as_str);
        if field("LoadState") != "loaded" {
            return Ok(Observation::Unknown);
        }
        if !matches!(field("ActiveState"), "inactive" | "failed") {
            return Ok(Observation::Live);
        }
        let started = micros(&service, "InactiveExitTimestamp")?;
        let ended = micros(&service, "InactiveEnterTimestamp")?;
        if started == 0 || ended < started {
            return Ok(Observation::Unknown);
        }
        if !slice_empty(plan)? {
            return Ok(Observation::Live);
        }
        let cutoff = micros(
            &format!("{}-cutoff.service", plan.unit),
            "InactiveExitTimestamp",
        )?;
        let exit = (field("ExecMainCode") == "1").then(|| field("ExecMainStatus").parse().ok());
        let exit = exit.flatten();
        Ok(Observation::Empty(End {
            key: plan.request.key,
            unit: plan.unit.clone(),
            start: plan.start,
            empty: Moment(ended / 1000),
            cause: cause(cutoff, ended, field("Result"), exit),
            exit,
            release: release_of(field("InvocationID")).ok_or(Error::Unknown)?,
        }))
    }

    fn stop(&self, plan: &Plan) -> Result<(), Error> {
        let service = format!("{}.service", plan.unit);
        run("systemctl", &words(["stop", "--no-block", &service]))
            .map(drop)
            .map_err(Error::Failed)
    }

    /// SIGKILL to every process of the unit. The manager then takes the unit down as it does any that died.
    fn kill(&self, plan: &Plan) -> Result<(), Error> {
        let service = format!("{}.service", plan.unit);
        run("systemctl", &words(["kill", "--signal=SIGKILL", &service]))
            .map(drop)
            .map_err(Error::Failed)
    }

    /// One stop for each unit: a stop that names a unit the manager does not hold fails whole,
    /// and stops none of the others (systemd 262: "Unit … not loaded.", exit 5).
    fn disarm(&self, plan: &Plan) -> Result<(), Error> {
        let units = armed_units(plan);
        for unit in &units {
            // A unit that was never made fails its stop; what is left decides.
            let _ = run("systemctl", &words(["stop", unit]));
        }
        for unit in &units {
            let state = show(unit, "ActiveState")?;
            let gone = |state: &String| matches!(state.as_str(), "inactive" | "failed");
            if !state.get("ActiveState").is_some_and(gone) {
                return Err(Error::Unknown);
            }
        }
        Ok(())
    }
}

/// Every unit `isolate` and `arm` made, what could start the service before the service itself.
fn armed_units(plan: &Plan) -> [String; 4] {
    [".path", "-cutoff.timer", ".service", ".slice"].map(|kind| format!("{}{kind}", plan.unit))
}

/// The last step of `isolate`: the manager starts the slice with the bounds of the whole tree.
fn slice(plan: &Plan) -> Result<(), Error> {
    run("busctl", &slice_call(plan))
        .map(drop)
        .map_err(Error::Failed)
}

/// The steps of `arm`, in their order; the first that fails says why.
fn arming(plan: &Plan, recorder: &Path) -> Result<(), Failed> {
    if !safe(recorder) {
        let why = "the manager's property syntax does not take this path as written";
        return Err(step(&format!("arm in {}", recorder.display()), why));
    }
    for (name, script) in [("record", RECORDER), ("cutoff", CUTOFF)] {
        let path = recorder.join(format!("{}.{name}.sh", plan.unit));
        let failed =
            |error: std::io::Error| step(&format!("write {}", path.display()), &error.to_string());
        let mut file = File::create_new(&path).map_err(failed)?;
        file.write_all(script.as_bytes()).map_err(failed)?;
    }
    run("systemd-run", &held_service(plan, recorder))?;
    let at = plan.term.0.saturating_sub(margin(plan));
    let now = now_ms().ok_or_else(|| step("arm", "the clock reads before 1970"))?;
    let Some(after) = at.checked_sub(now).filter(|ms| *ms > 0) else {
        let why = format!("the cutoff, due at {at} ms, is not ahead of the clock at {now} ms");
        return Err(step("arm the cutoff", &why));
    };
    run("systemd-run", &cutoff_timer(plan, recorder, after)).map(drop)
}

/// A step of the backend's own that failed, named as what it did, and why.
fn step(what: &str, why: &str) -> Failed {
    Failed::new(what, None, why)
}

/// The cutoff fired before the unit ended; else a main process killed in a clean stop was
/// stopped; else the job ended on its own.
fn cause(cutoff: u64, ended: u64, result: &str, exit: Option<i32>) -> Cause {
    if cutoff != 0 && cutoff <= ended {
        Cause::Cutoff
    } else if result == "success" && exit.is_none() {
        Cause::Stopped
    } else {
        Cause::Exited
    }
}

/// The release evidence id of an invocation: the recorder's first line, built the same way.
fn release_of(invocation: &str) -> Option<Id> {
    if !hex::is_lower_hex(invocation, Some(32)) {
        return None;
    }
    crate::journal::id_of(&format!("01{invocation}{}", "0".repeat(32))).ok()
}

/// The margin the manager's own latency may use before `term` and before the deadline.
fn margin(plan: &Plan) -> u64 {
    (plan.request.bounds.grace_ms / 8).min(50)
}

/// From TERM to KILL: the grace less three margins, never zero (zero means no limit).
fn stop_ms(plan: &Plan) -> u64 {
    plan.request
        .bounds
        .grace_ms
        .saturating_sub(3 * margin(plan))
        .max(1)
}

fn now_ms() -> Option<u64> {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(since.as_millis()).ok()
}

/// A path the manager's property syntax takes as written: no space, quote, `$`, `%` or `:`.
fn safe(path: &Path) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"/._-".contains(&b);
    path.to_str().is_some_and(|text| text.bytes().all(plain))
}

/// The mirror's files the job may read: the entry and the inputs, nothing else.
fn readable(request: &Request) -> impl Iterator<Item = PathBuf> + '_ {
    let inputs = request.inputs.iter().map(|(path, _)| path);
    [&request.entry]
        .into_iter()
        .chain(inputs)
        .map(|path| request.mirror.join(path))
}

/// The account's uid: it exists, it is not root and it is not the caller's own.
fn account_uid(account: &str) -> Result<u32, Error> {
    let entry = run("getent", &words(["passwd", account])).map_err(|_| Error::Account)?;
    let mut fields = entry.trim_end().split(':');
    let named = fields.next() == Some(account);
    let uid: u32 = fields
        .nth(1)
        .and_then(|uid| uid.parse().ok())
        .ok_or(Error::Account)?;
    if !named || uid == 0 || uid == own_uid()? {
        Err(Error::Account)
    } else {
        Ok(uid)
    }
}

/// The uid this process runs as.
fn own_uid() -> Result<u32, Error> {
    let own = fs::metadata("/proc/self").map_err(|_| Error::Isolation)?;
    Ok(own.uid())
}

/// Gives the account a scratch its caller has just made for the job, and so owns. Only root can; any other scratch stays
/// as it is, for `isolate` to judge.
fn given_to(scratch: &Path, uid: u32) -> Result<(), Error> {
    let made = fs::symlink_metadata(scratch).map_err(|_| Error::Isolation)?;
    if made.is_dir() && made.uid() == own_uid()? {
        lchown(scratch, Some(uid), None).map_err(|_| Error::Isolation)?;
    }
    Ok(())
}

/// The size in bytes of the filesystem that holds `path`.
fn disk(path: &Path) -> Result<u64, Error> {
    let path = path.to_str().ok_or(Error::Isolation)?;
    let out = run("stat", &words(["--file-system", "--format=%S %b", path]));
    let out = out.map_err(|_| Error::Isolation)?;
    let mut numbers = out.split_whitespace().map(str::parse::<u64>);
    match (numbers.next(), numbers.next()) {
        (Some(Ok(block)), Some(Ok(blocks))) => block.checked_mul(blocks).ok_or(Error::Isolation),
        _ => Err(Error::Isolation),
    }
}

/// The manager call that starts the slice with the bounds of the whole tree.
fn slice_call(plan: &Plan) -> Vec<String> {
    let bounds = &plan.request.bounds;
    let mut properties = vec![
        words(["MemoryMax", "t", &bounds.memory_bytes.to_string()]),
        words(["MemorySwapMax", "t", "0"]),
        words(["TasksMax", "t", &bounds.tasks.to_string()]),
        words(["DevicePolicy", "s", "closed"]),
    ];
    let nodes = nodes(bounds);
    if !nodes.is_empty() {
        let mut allowed = words(["DeviceAllow", "a(ss)", &nodes.len().to_string()]);
        let each = nodes
            .iter()
            .map(|node| [node.display().to_string(), "rw".into()]);
        allowed.extend(each.flatten());
        properties.push(allowed);
    }
    let manager = "org.freedesktop.systemd1.Manager";
    let head = [
        "call",
        SYSTEMD,
        "/org/freedesktop/systemd1",
        manager,
        "StartTransientUnit",
    ];
    let mut call = words(head);
    call.push("ssa(sv)a(sa(sv))".to_string());
    call.extend([format!("{}.slice", plan.unit), "fail".to_string()]);
    call.push(properties.len().to_string());
    call.extend(properties.into_iter().flatten());
    call.push("0".to_string());
    call
}

/// The `systemd-run` arguments of the held service: every wall, its stop sequence, its recorder.
fn held_service(plan: &Plan, recorder: &Path) -> Vec<String> {
    let request = &plan.request;
    let (dir, unit) = (recorder.display(), &plan.unit);
    let mut args = vec![
        format!("--unit={unit}"),
        format!("--slice={unit}.slice"),
        format!("--uid={}", request.account),
        format!("--working-directory={}", request.scratch.display()),
        format!("--path-property=PathExists={dir}/{unit}.exec"),
        "--service-type=exec".to_string(),
        "--expand-environment=no".to_string(),
    ];
    let properties = walls(plan, recorder)
        .into_iter()
        .chain(device_walls(&request.bounds));
    args.extend(properties.map(|property| format!("--property={property}")));
    args.push("--".to_string());
    args.push(request.mirror.join(&request.entry).display().to_string());
    args.extend(request.args.iter().cloned());
    args
}

/// Socket family and socket-file policy of a unit: paired in one type so a unit never allows
/// `AF_UNIX` without also hiding the host's socket files.
#[derive(Clone, Copy)]
enum SocketWall {
    /// No card: empty allow list (no family at all, `AF_UNIX` included) and no extra path wall.
    Closed,
    /// A named card: `AF_UNIX` alone, paired with `InaccessiblePaths=-...` over
    /// [`HOST_SOCKET_PATHS`]. The second card proof (24 Dec 22:26, RTX 4090, systemd 262) showed
    /// `libcuda.so.1`'s `cuInit` returns `CUDA_ERROR_OPERATING_SYSTEM (304)` when `AF_UNIX` is
    /// blocked, and passes with `RestrictAddressFamilies=AF_UNIX` alone.
    LocalForCard,
}

impl SocketWall {
    fn for_bounds(bounds: &Bounds) -> Self {
        if bounds.device.is_some() {
            Self::LocalForCard
        } else {
            Self::Closed
        }
    }

    fn address_families(self) -> &'static str {
        match self {
            // No family at all: an empty allow list. `none` is the word of a unit file; systemd 262
            // takes it from `systemd-run` as the name of a family and refuses the whole unit.
            Self::Closed => "RestrictAddressFamilies=",
            // `libcuda.so.1` needs `AF_UNIX` (`cuInit` answers `CUDA_ERROR_OPERATING_SYSTEM` (304)
            // without it on systemd 262); IP stays closed (`PrivateNetwork=yes`,
            // `IPAddressDeny=any`), abstract sockets stay isolated (`PrivateNetwork=yes`), and
            // `inaccessible_sockets` hides host socket files.
            Self::LocalForCard => "RestrictAddressFamilies=AF_UNIX",
        }
    }

    fn inaccessible_sockets(self) -> Option<String> {
        match self {
            Self::Closed => None,
            Self::LocalForCard => Some(closed_host_sockets()),
        }
    }
}

fn closed_host_sockets() -> String {
    let mut property = String::from("InaccessiblePaths=");
    for (index, path) in HOST_SOCKET_PATHS.iter().enumerate() {
        if index > 0 {
            property.push(' ');
        }
        property.push('-');
        property.push_str(path);
    }
    property
}

fn walls(plan: &Plan, recorder: &Path) -> Vec<String> {
    let request = &plan.request;
    let bounds = &request.bounds;
    let (dir, unit) = (recorder.display(), &plan.unit);
    let sockets = SocketWall::for_bounds(bounds);
    let mut walls = words([
        "ExitType=cgroup",
        "KillMode=control-group",
        "KillSignal=SIGTERM",
        "SendSIGKILL=yes",
        "MemorySwapMax=0",
        "PrivateNetwork=yes",
        "IPAddressDeny=any",
        sockets.address_families(),
        "PrivateIPC=yes",
        "ProtectSystem=strict",
        "ProtectHome=tmpfs",
        "PrivateTmp=yes",
        "ProtectProc=invisible",
        "NoNewPrivileges=yes",
        "ProtectKernelTunables=yes",
        "ProtectKernelModules=yes",
        "ProtectControlGroups=yes",
        "RestrictSUIDSGID=yes",
        "CapabilityBoundingSet=",
        "UMask=0077",
        "InaccessiblePaths=-/root -/srv -/opt -/mnt -/media -/var/lib",
    ]);
    if let Some(closed) = sockets.inaccessible_sockets() {
        walls.push(closed);
    }
    walls.extend([
        format!("TimeoutStopSec={}ms", stop_ms(plan)),
        format!("MemoryMax={}", bounds.memory_bytes),
        format!("TasksMax={}", bounds.tasks),
        format!("LimitFSIZE={}", bounds.disk_bytes),
        format!("TemporaryFileSystem={}:ro", request.mirror.display()),
        format!("BindPaths={}", request.scratch.display()),
        format!("InaccessiblePaths=-{dir}"),
        format!("ExecStopPost=+/bin/sh {dir}/{unit}.record.sh {dir} {unit}"),
    ]);
    walls.extend(readable(request).map(|path| format!("BindReadOnlyPaths={}", path.display())));
    walls
}

/// The device nodes of the unit, all it may open beside the manager's pseudo devices: none for a job without a device.
/// One of NVIDIA's cards cannot be used by its own node alone: every program reaches the card through the two control
/// nodes of the driver as well. They belong to no card, and the node of another card is never here (README.md).
fn nodes(bounds: &Bounds) -> Vec<PathBuf> {
    let Some(device) = &bounds.device else {
        return Vec::new();
    };
    let mut nodes = vec![device_path(device)];
    let minor = nodes[0].to_str().and_then(|own| own.strip_prefix(CARD));
    if minor.is_some_and(|minor| minor.parse::<u32>().is_ok()) {
        nodes.extend(CARD_CONTROL.map(PathBuf::from));
    }
    nodes
}

fn device_walls(bounds: &Bounds) -> Vec<String> {
    let nodes = nodes(bounds);
    if nodes.is_empty() {
        return words(["PrivateDevices=yes"]);
    }
    let mut walls = words(["DevicePolicy=closed"]);
    let allowed = nodes
        .iter()
        .map(|node| format!("DeviceAllow={} rw", node.display()));
    walls.extend(allowed);
    walls
}

/// The `systemd-run` arguments of the cutoff timer, `after_ms` from now.
fn cutoff_timer(plan: &Plan, recorder: &Path, after_ms: u64) -> Vec<String> {
    let (dir, unit) = (recorder.display(), &plan.unit);
    vec![
        format!("--unit={unit}-cutoff"),
        format!("--on-active={after_ms}ms"),
        "--timer-property=AccuracySec=1us".to_string(),
        "--property=Type=oneshot".to_string(),
        "--expand-environment=no".to_string(),
        "--".to_string(),
        "/bin/sh".to_string(),
        format!("{dir}/{unit}.cutoff.sh"),
        dir.to_string(),
        unit.clone(),
    ]
}

/// `systemctl show` of `unit`: the named properties by name.
fn show(unit: &str, properties: &str) -> Result<BTreeMap<String, String>, Error> {
    let out = run(
        "systemctl",
        &words(["show", unit, "--property", properties]),
    );
    let out = out.map_err(|_| Error::Unknown)?;
    let pairs = out.lines().filter_map(|line| line.split_once('='));
    Ok(pairs
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect())
}

/// A timestamp property of `unit` in microseconds since the epoch (0: never).
fn micros(unit: &str, property: &str) -> Result<u64, Error> {
    let path = object_path(unit);
    let interface = "org.freedesktop.systemd1.Unit";
    let out = run(
        "busctl",
        &words(["get-property", SYSTEMD, &path, interface, property]),
    );
    let out = out.map_err(|_| Error::Unknown)?;
    let value = out
        .trim()
        .strip_prefix("t ")
        .and_then(|value| value.parse().ok());
    value.ok_or(Error::Unknown)
}

/// The manager's object path of a unit: every byte but a letter or a digit as `_` and two hex.
fn object_path(unit: &str) -> String {
    let mut path = String::from("/org/freedesktop/systemd1/unit/");
    for byte in unit.bytes() {
        if byte.is_ascii_alphanumeric() {
            path.push(char::from(byte));
        } else {
            path.push('_');
            hex::encode_into(&[byte], &mut path);
        }
    }
    path
}

/// Whether the slice's cgroup holds no process: the kernel's own `populated 0`.
fn slice_empty(plan: &Plan) -> Result<bool, Error> {
    let slice = show(&format!("{}.slice", plan.unit), "ControlGroup")?;
    let group = slice.get("ControlGroup").map_or("", String::as_str);
    if group.is_empty() {
        return Ok(true);
    }
    match fs::read_to_string(format!("/sys/fs/cgroup{group}/cgroup.events")) {
        Ok(events) => Ok(events.lines().any(|line| line == "populated 0")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
        Err(_) => Err(Error::Unknown),
    }
}

fn words<const N: usize>(items: [&str; N]) -> Vec<String> {
    items.map(String::from).to_vec()
}

/// The standard output of a host program that succeeded; its diagnostics go to our stderr. One
/// that failed gives back what it said, and says it on our stderr as well.
fn run(program: &str, args: &[String]) -> Result<String, Failed> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    stand_ins(&mut command);
    let line = || told(program, args);
    let out = command
        .output()
        .map_err(|error| Failed::new(&line(), None, &error.to_string()))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if out.status.success() {
        eprint!("{stderr}");
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let mut said = stderr.trim_end().to_string();
    if let Some(signal) = out.status.signal() {
        said = format!("{said}\n(ended by signal {signal})")
            .trim_start()
            .to_string();
    }
    let failed = Failed::new(&line(), out.status.code(), &said);
    eprintln!("{failed}");
    Err(failed)
}

/// The command line of a host program as it is told: every word up to `--` and the program
/// after it. The words of the job's own program behind it are counted, never shown.
fn told(program: &str, args: &[String]) -> String {
    let mut line = quoted(program);
    let mut args = args.iter();
    for arg in args.by_ref() {
        line = format!("{line} {}", quoted(arg));
        if arg == "--" {
            break;
        }
    }
    if let Some(entry) = args.next() {
        line = format!("{line} {}", quoted(entry));
    }
    match args.count() {
        0 => line,
        1 => format!("{line} (and 1 word more, not shown)"),
        more => format!("{line} (and {more} words more, not shown)"),
    }
}

/// A word as a shell reads it back: as it is when it is plain, else between single quotes.
fn quoted(word: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"/._-=:,+@%".contains(&b);
    if !word.is_empty() && word.bytes().all(plain) {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// Under test, a test's stand-ins answer for the host's programs, once it put them on the path.
#[cfg(test)]
fn stand_ins(command: &mut Command) {
    tests::STAND_INS.with_borrow(|folder| {
        if let Some(folder) = folder {
            command.env("PATH", folder);
        }
    });
}

#[cfg(not(test))]
fn stand_ins(_: &mut Command) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{JobControl, SAID_BYTES};
    use core_pack_api::ContentHash;
    use core_pack_api::base::Purpose;
    use std::cell::RefCell;
    use std::os::unix::fs::PermissionsExt;

    thread_local! {
        /// The folder of this test's stand-ins for the host's programs: the one path `run` looks in.
        pub(super) static STAND_INS: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }

    /// What systemd 262 says when it refuses the held service (README.md, "`RestrictAddressFamilies`
    /// on systemd 262").
    const REFUSED: &str =
        "Failed to start transient path unit: Failed to set unit properties: Invalid argument";

    fn plan(grace_ms: u64) -> Plan {
        let request = Request {
            key: Id::of(Purpose::new("test.host.job.unit.linux"), &[]),
            mirror: PathBuf::from("/mirror"),
            entry: PathBuf::from("bin/job"),
            pin: ContentHash::of(b"job"),
            args: vec!["--once".to_string()],
            inputs: vec![(PathBuf::from("input"), ContentHash::of(b"input"))],
            scratch: PathBuf::from("/scratch"),
            outputs: Vec::new(),
            account: "job".to_string(),
            bounds: Bounds {
                memory_bytes: 1 << 20,
                tasks: 8,
                disk_bytes: 1 << 20,
                device: None,
                maximum_ms: 10_000,
                grace_ms,
            },
        };
        crate::bind(request, Moment(1_000)).unwrap()
    }

    #[test]
    fn the_recorder_writes_the_release_id_observe_expects() {
        let dir = tempfile::tempdir().unwrap();
        let unit = "oneiron-job-recorded";
        let invocation = "0123456789abcdef0123456789abcdef";
        let folder = dir.path().to_str().unwrap();
        for result in ["timeout", "success"] {
            let mut recorder = Command::new("/bin/sh");
            recorder.args(["-c", RECORDER, "recorder", folder, unit]);
            recorder
                .env("INVOCATION_ID", invocation)
                .env("SERVICE_RESULT", result);
            assert!(recorder.status().unwrap().success());
        }
        let text = fs::read_to_string(dir.path().join(format!("{unit}.release"))).unwrap();
        let first = text.lines().next().unwrap();
        assert_eq!(crate::journal::id_of(first).ok(), release_of(invocation));
        assert!(text.contains("result timeout\n"), "written once: {text}");
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            1,
            "nothing staged is left"
        );
        assert_eq!(release_of("0123"), None);
        assert_eq!(release_of(&invocation.to_uppercase()), None);
    }

    #[test]
    fn the_journal_is_no_workload_argument() {
        let plan = plan(2_000);
        let args = held_service(&plan, Path::new("/journal"));
        let workload = args.iter().position(|arg| arg == "--").unwrap();
        assert_eq!(args[workload + 1..], ["/mirror/bin/job", "--once"]);
        let unit = &plan.unit;
        let recorder = format!("ExecStopPost=+/bin/sh /journal/{unit}.record.sh /journal {unit}");
        for property in [
            "InaccessiblePaths=-/journal",
            recorder.as_str(),
            "BindReadOnlyPaths=/mirror/bin/job",
            "BindReadOnlyPaths=/mirror/input",
            "TemporaryFileSystem=/mirror:ro",
            "BindPaths=/scratch",
            "PrivateNetwork=yes",
            "PrivateDevices=yes",
            "ExitType=cgroup",
            "KillMode=control-group",
            "MemoryMax=1048576",
            "TasksMax=8",
        ] {
            assert!(
                args.contains(&format!("--property={property}")),
                "{property}"
            );
        }
        let call = slice_call(&plan);
        assert_eq!(
            call[6..9],
            [format!("{unit}.slice"), "fail".to_string(), "4".to_string()]
        );
        assert_eq!(call[9..12], ["MemoryMax", "t", "1048576"]);
        assert_eq!(call.last().map(String::as_str), Some("0"));
    }

    /// What the service of `plan` is told of devices.
    fn device_walls_of(plan: &Plan) -> Vec<String> {
        let service = held_service(plan, Path::new("/journal"));
        let of_devices = service.into_iter().filter(|arg| arg.contains("Device"));
        of_devices.collect()
    }

    /// Guards against a unit on one card that could open another, and against one that could not use its own. The slice
    /// bounds the whole tree, so it says the same as the service.
    #[test]
    fn a_unit_that_names_a_card_is_allowed_that_cards_nodes_and_no_other_device() {
        let mut plan = plan(2_000);
        plan.request.bounds.device = Some("nvidia1".into());
        assert_eq!(
            device_walls_of(&plan),
            [
                "--property=DevicePolicy=closed",
                "--property=DeviceAllow=/dev/nvidia1 rw",
                "--property=DeviceAllow=/dev/nvidiactl rw",
                "--property=DeviceAllow=/dev/nvidia-uvm rw",
            ]
        );
        let slice = slice_call(&plan).join(" ");
        let allowed = "DevicePolicy s closed \
            DeviceAllow a(ss) 3 /dev/nvidia1 rw /dev/nvidiactl rw /dev/nvidia-uvm rw 0";
        assert!(slice.ends_with(allowed), "{slice}");
    }

    #[test]
    fn a_unit_that_names_no_card_gets_private_devices() {
        let plan = plan(2_000);
        assert_eq!(device_walls_of(&plan), ["--property=PrivateDevices=yes"]);
        let slice = slice_call(&plan).join(" ");
        assert!(slice.ends_with("DevicePolicy s closed 0"), "{slice}");
    }

    #[test]
    fn the_stop_sequence_fits_in_the_grace() {
        for grace in [1, 7, 8, 100, 2_000, 9_999] {
            let plan = plan(grace);
            assert!(stop_ms(&plan) >= 1, "{grace}");
            assert!(stop_ms(&plan) + 3 * margin(&plan) <= grace, "{grace}");
        }
        let plan = plan(2_000);
        let timer = cutoff_timer(&plan, Path::new("/journal"), 7_950);
        assert!(timer.contains(&"--on-active=7950ms".to_string()));
        assert!(timer.contains(&"--timer-property=AccuracySec=1us".to_string()));
    }

    #[test]
    fn a_disarm_names_every_unit_a_launch_makes() {
        let plan = plan(2_000);
        let named = armed_units(&plan);
        let service = held_service(&plan, Path::new("/journal"));
        assert!(service.contains(&format!("--slice={}", named[3])));
        assert_eq!(format!("{}.service", plan.unit), named[2]);
        assert!(slice_call(&plan).contains(&named[3]));
        let timer = cutoff_timer(&plan, Path::new("/journal"), 1).join(" ");
        assert!(
            named[1].ends_with("-cutoff.timer") && timer.contains(&format!("{}-cutoff", plan.unit))
        );
        assert_eq!(named[0], format!("{}.path", plan.unit));
    }

    #[test]
    fn the_manager_names_and_causes() {
        let path = object_path("oneiron-job-01ab.service");
        assert_eq!(
            path,
            "/org/freedesktop/systemd1/unit/oneiron_2djob_2d01ab_2eservice"
        );
        assert_eq!(cause(5, 9, "timeout", Some(0)), Cause::Cutoff);
        assert_eq!(cause(10, 9, "success", Some(0)), Cause::Exited);
        assert_eq!(cause(0, 9, "success", None), Cause::Stopped);
        assert_eq!(cause(0, 9, "signal", None), Cause::Exited);
        assert_eq!(device_path("card-1"), Path::new("/dev/card-1"));
        assert_eq!(device_path("/dev/dri/card1"), Path::new("/dev/dri/card1"));
        assert!(safe(Path::new("/srv/job-1/scratch_2.d")));
        assert!(!safe(Path::new("/srv/job 1")) && !safe(Path::new("/srv/a:b")));
    }

    /// The first line of each stand-in: how it was called goes to the log beside it.
    const LOGGED: &str = r#"echo "${0##*/} $*" >> "${0%/*}/log""#;

    /// `systemd-run` as it failed: it says what the file `says` beside it holds, and exits 1.
    const SYSTEMD_RUN: &str = r#"while IFS= read -r line
do
  printf '%s\n' "$line" >&2
done < "${0%/*}/says"
exit 1"#;

    /// `systemctl` of a manager that holds slices alone: it shows every unit inactive and, as
    /// systemd 262 does, stops nothing of a call that names a unit it does not hold.
    const SYSTEMCTL: &str = r#"case $1 in
show)
  echo ActiveState=inactive
  ;;
stop)
  shift
  for unit in "$@"
  do
    case $unit in
    *.slice)
      ;;
    *)
      echo "Failed to stop $unit: Unit $unit not loaded." >&2
      exit 5
      ;;
    esac
  done
  echo "stopped $*" >> "${0%/*}/log"
  ;;
esac"#;

    /// Stand-ins for `busctl`, `systemd-run` and `systemctl` on this test's path, in a folder of
    /// their own; `systemd-run` says `said`.
    fn programs(said: &str) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("says"), format!("{said}\n")).unwrap();
        let programs = [
            ("busctl", ""),
            ("systemd-run", SYSTEMD_RUN),
            ("systemctl", SYSTEMCTL),
        ];
        for (name, script) in programs {
            let path = folder.path().join(name);
            fs::write(&path, format!("#!/bin/sh\n{LOGGED}\n{script}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        STAND_INS.set(Some(folder.path().to_path_buf()));
        folder
    }

    #[test]
    fn a_failed_systemd_run_gives_back_its_command_its_status_and_its_words() {
        let more = "x".repeat(3 * SAID_BYTES);
        let said = format!("{REFUSED}\n{more}");
        let _programs = programs(&said);
        let journal = tempfile::tempdir().unwrap();
        let plan = plan(2_000);
        let failed = match Linux.arm(&plan, journal.path()) {
            Err(Error::Failed(failed)) => failed,
            other => panic!("{other:?}"),
        };
        let unit = format!("--unit={}", plan.unit);
        assert!(
            failed.command.starts_with(&format!("systemd-run {unit} ")),
            "{}",
            failed.command
        );
        // The family list systemd 262 takes: `none` would be the name of a family to it.
        assert!(
            failed
                .command
                .contains(" --property=RestrictAddressFamilies= ")
        );
        assert!(
            !failed.command.contains("--once"),
            "the job's own words stay unsaid"
        );
        assert_eq!(failed.status, Some(1));
        let bound = format!(" ... ({} bytes more)", said.len() - SAID_BYTES);
        assert_eq!(failed.stderr, format!("{}{bound}", &said[..SAID_BYTES]));
        assert!(
            failed
                .to_string()
                .contains(&format!("exited with 1: {REFUSED}"))
        );
    }

    #[test]
    fn a_unit_that_names_a_card_allows_local_sockets_only() {
        for device in ["nvidia1", "/dev/nvidia0"] {
            let mut plan = plan(2_000);
            plan.request.bounds.device = Some(device.into());
            let args = held_service(&plan, Path::new("/journal"));
            let command = told("systemd-run", &args);
            assert!(
                command.contains(" --property=RestrictAddressFamilies=AF_UNIX "),
                "{command}"
            );
            let families: Vec<_> = args
                .iter()
                .filter(|arg| arg.starts_with("--property=RestrictAddressFamilies="))
                .collect();
            assert_eq!(families, ["--property=RestrictAddressFamilies=AF_UNIX"]);
            assert!(args.contains(&"--property=PrivateNetwork=yes".to_string()));
            assert!(args.contains(&"--property=IPAddressDeny=any".to_string()));
        }
    }

    #[test]
    fn a_unit_that_names_no_card_allows_no_family() {
        let plan = plan(2_000);
        let args = held_service(&plan, Path::new("/journal"));
        let command = told("systemd-run", &args);
        assert!(
            command.contains(" --property=RestrictAddressFamilies= "),
            "{command}"
        );
        let families: Vec<_> = args
            .iter()
            .filter(|arg| arg.starts_with("--property=RestrictAddressFamilies="))
            .collect();
        assert_eq!(families, ["--property=RestrictAddressFamilies="]);
        let hidden: Vec<_> = args
            .iter()
            .filter(|arg| arg.starts_with("--property=InaccessiblePaths="))
            .collect();
        assert_eq!(
            hidden,
            [
                "--property=InaccessiblePaths=-/root -/srv -/opt -/mnt -/media -/var/lib",
                "--property=InaccessiblePaths=-/journal",
            ]
        );
    }

    #[test]
    fn a_unit_that_names_a_card_cannot_reach_the_hosts_socket_files() {
        let mut card = plan(2_000);
        card.request.bounds.device = Some("nvidia1".into());
        let args = held_service(&card, Path::new("/journal"));
        let hidden: Vec<&str> = args
            .iter()
            .filter_map(|arg| arg.strip_prefix("--property=InaccessiblePaths="))
            .flat_map(str::split_whitespace)
            .collect();
        for required in [
            "/run/dbus",
            "/run/systemd",
            "/run/user",
            "/var/run/dbus",
            "/dev/log",
        ] {
            let entry = format!("-{required}");
            assert!(
                hidden.contains(&entry.as_str()),
                "missing required socket wall {required}: {hidden:?}"
            );
        }
        for path in HOST_SOCKET_PATHS {
            assert!(safe(Path::new(path)), "unsafe socket path: {path}");
            let entry = format!("-{path}");
            assert!(hidden.contains(&entry.as_str()), "not closed: {path}");
        }
        for left_open in [
            "/run",
            "/run/nvidia-persistenced",
            "/run/nvidia-persistenced/socket",
            "/run/udev",
            "/run/udev/data",
        ] {
            assert!(
                !hidden.iter().any(|entry| {
                    let closed = entry.strip_prefix('-').unwrap_or(entry);
                    Path::new(left_open).starts_with(closed)
                }),
                "{left_open} must stay open: {hidden:?}"
            );
        }
        let plain = plan(2_000);
        let mut expected = walls(&plain, Path::new("/journal"));
        let af = expected
            .iter()
            .position(|wall| wall == "RestrictAddressFamilies=")
            .unwrap();
        expected[af] = "RestrictAddressFamilies=AF_UNIX".to_string();
        let after = expected
            .iter()
            .position(|wall| wall == "InaccessiblePaths=-/root -/srv -/opt -/mnt -/media -/var/lib")
            .unwrap();
        expected.insert(after + 1, closed_host_sockets());
        assert_eq!(walls(&card, Path::new("/journal")), expected);
    }

    /// The host's own `isolate` but for its account and its scratch, which a test cannot give
    /// away: the slice is made by the manager as it is for a job.
    struct Sliced;

    impl Backend for Sliced {
        fn isolate(&self, plan: &Plan) -> Result<(), Error> {
            slice(plan)
        }
        fn arm(&self, plan: &Plan, recorder: &Path) -> Result<(), Error> {
            Linux.arm(plan, recorder)
        }
        fn exec(&self, plan: &Plan) -> Result<(), Error> {
            Linux.exec(plan)
        }
        fn observe(&self, plan: &Plan) -> Result<Observation, Error> {
            Linux.observe(plan)
        }
        fn stop(&self, plan: &Plan) -> Result<(), Error> {
            Linux.stop(plan)
        }
        fn disarm(&self, plan: &Plan) -> Result<(), Error> {
            Linux.disarm(plan)
        }
    }

    #[test]
    fn an_arm_that_fails_after_isolate_stops_the_slice_it_made() {
        let programs = programs(REFUSED);
        let place = tempfile::tempdir().unwrap();
        let mut request = plan(2_000).request;
        request.mirror = place.path().join("mirror");
        request.scratch = place.path().join("scratch");
        fs::create_dir_all(request.mirror.join("bin")).unwrap();
        fs::write(request.mirror.join("bin/job"), b"job").unwrap();
        fs::write(request.mirror.join("input"), b"input").unwrap();
        fs::create_dir(&request.scratch).unwrap();
        let control = JobControl::open(&place.path().join("journal")).unwrap();
        let failed = match control.launch(&request, Moment(1_000), &Sliced) {
            Err(Error::Failed(failed)) => failed,
            other => panic!("{other:?}"),
        };
        assert_eq!((failed.status, failed.stderr.as_str()), (Some(1), REFUSED));
        let log = fs::read_to_string(programs.path().join("log")).unwrap();
        let slice = format!("oneiron-job-{}.slice", request.key.to_hex());
        let made = log
            .find(&format!("busctl call {SYSTEMD} "))
            .expect("the slice was made");
        let stopped = log
            .find(&format!("\nstopped {slice}\n"))
            .expect("the slice is stopped");
        assert!(made < stopped, "{log}");
        let end = control
            .end(request.key)
            .unwrap()
            .expect("the key has its end");
        assert_eq!(
            (end.cause, end.empty, end.exit),
            (Cause::Failed, end.start, None)
        );
        let kept = control
            .failed(request.key)
            .unwrap()
            .expect("the words are kept");
        assert!(
            kept.ends_with(&format!("exited with 1: {REFUSED}")),
            "{kept}"
        );
    }
}
