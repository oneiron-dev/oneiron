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
//! - `disarm`: stops the path unit, the timer, the held service and the slice, then looks at each.
//!
//! The stop sequence: TERM to every process of the unit, KILL after the grace less three
//! margins, the manager waiting for the cgroup to empty, then the recorder. The service counts
//! as running while any process of its cgroup lives (`ExitType=cgroup`): the end is the whole
//! tree empty, not the exit of its first process.

use crate::check::device_path;
use crate::{Backend, Bounds, Cause, End, Error, Linux, Observation, Plan, Request};
use core_pack_api::base::{Id, hex};
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, lchown};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const SYSTEMD: &str = "org.freedesktop.systemd1";

/// The node of one of NVIDIA's cards is this and the card's minor number.
const CARD: &str = "/dev/nvidia";
/// The control nodes of their driver, one of each on a machine whatever the number of its cards.
const CARD_CONTROL: [&str; 2] = ["/dev/nvidiactl", "/dev/nvidia-uvm"];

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
        run("busctl", &slice_call(plan))
            .map(drop)
            .ok_or(Error::Isolation)
    }

    fn arm(&self, plan: &Plan, recorder: &Path) -> Result<(), Error> {
        if !safe(recorder) {
            return Err(Error::Arm);
        }
        for (name, script) in [("record", RECORDER), ("cutoff", CUTOFF)] {
            let path = recorder.join(format!("{}.{name}.sh", plan.unit));
            let mut file = File::create_new(path).map_err(|_| Error::Arm)?;
            file.write_all(script.as_bytes()).map_err(|_| Error::Arm)?;
        }
        run("systemd-run", &held_service(plan, recorder)).ok_or(Error::Arm)?;
        let at = plan.term.0.saturating_sub(margin(plan));
        let after = at
            .checked_sub(now_ms()?)
            .filter(|ms| *ms > 0)
            .ok_or(Error::Arm)?;
        run("systemd-run", &cutoff_timer(plan, recorder, after))
            .map(drop)
            .ok_or(Error::Arm)
    }

    fn exec(&self, plan: &Plan) -> Result<(), Error> {
        let service = format!("{}.service", plan.unit);
        run("systemctl", &words(["start", &service]))
            .map(drop)
            .ok_or(Error::Unknown)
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
            .ok_or(Error::Unknown)
    }

    /// SIGKILL to every process of the unit. The manager then takes the unit down as it does any that died.
    fn kill(&self, plan: &Plan) -> Result<(), Error> {
        let service = format!("{}.service", plan.unit);
        run("systemctl", &words(["kill", "--signal=SIGKILL", &service]))
            .map(drop)
            .ok_or(Error::Unknown)
    }

    fn disarm(&self, plan: &Plan) -> Result<(), Error> {
        let units = armed_units(plan);
        let stop: Vec<String> = ["stop".to_string()]
            .into_iter()
            .chain(units.clone())
            .collect();
        // A unit that was never made is an error of this call too; what is left decides.
        let _ = run("systemctl", &stop);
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

fn now_ms() -> Result<u64, Error> {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Arm)?;
    u64::try_from(since.as_millis()).map_err(|_| Error::Arm)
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
    let entry = run("getent", &words(["passwd", account])).ok_or(Error::Account)?;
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
    let out = out.ok_or(Error::Isolation)?;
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

fn walls(plan: &Plan, recorder: &Path) -> Vec<String> {
    let request = &plan.request;
    let bounds = &request.bounds;
    let (dir, unit) = (recorder.display(), &plan.unit);
    let mut walls = words([
        "ExitType=cgroup",
        "KillMode=control-group",
        "KillSignal=SIGTERM",
        "SendSIGKILL=yes",
        "MemorySwapMax=0",
        "PrivateNetwork=yes",
        "IPAddressDeny=any",
        "RestrictAddressFamilies=none",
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
    let out = out.ok_or(Error::Unknown)?;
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
    let out = out.ok_or(Error::Unknown)?;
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

/// The standard output of a host program that succeeded; its diagnostics go to our stderr.
fn run(program: &str, args: &[String]) -> Option<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::inherit());
    let out = command.output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::ContentHash;
    use core_pack_api::base::Purpose;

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
}
