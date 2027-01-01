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
//!   writes), with every wall, its stop sequence, and `OnSuccess=`/`OnFailure=` wiring to two
//!   separate host recorder services (`<unit>-record-ok.service` and `<unit>-record-fail.service`,
//!   each held behind its own path unit and running outside the job unit's mount view and slice);
//!   then the timer `<unit>-cutoff.timer`, whose separate host service stops the unit before `term`.
//! - `exec`: starts the held service, so the entry's first instruction runs inside every wall.
//! - `observe`: the manager's state of the service, its triggered host recorder and its cutoff,
//!   and the slice's cgroup.
//! - `disarm`: stops the path units, the cutoff timer, the job and recorder services, and the
//!   slice, one call each, then looks at each.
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

use crate::check::{apart, device_path, is_absolute_plain};
use crate::{Backend, Bounds, Cause, End, Error, Failed, Linux, Observation, Plan, Request};
use core_pack_api::base::{Id, hex};
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt, lchown};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

mod timing;

const SYSTEMD: &str = "org.freedesktop.systemd1";

/// One read-only host path that every job unit receives from the machine's base, and a clause
/// saying what needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaseEntry {
    pub path: &'static str,
    pub needed_by: &'static str,
}

/// The machine's read-only base for every job unit: one value in one place.
///
/// Covers the system software the tools this host offers need (`cards.rs` `TOOLS`/`UNIT_PATH`,
/// `/bin/sh`, `cp`, `python3`, `nvidia-smi`, and `libcuda.so.1`) and the specific `/etc` files
/// they need, each by name and with a clause saying what needs it. Every entry is bound read-only
/// without an ignore-missing prefix so a host upgrade that moves a needed path refuses the start
/// and names the path. No folder of the house is ever named here.
pub const MACHINE_BASE: &[BaseEntry] = &[
    BaseEntry {
        path: "/usr",
        needed_by: "system executables, shared libraries, and runtimes offered on UNIT_PATH (/usr/bin, /usr/sbin, /usr/local, /usr/lib, including python3, coreutils, nvidia-smi, and libcuda.so.1)",
    },
    BaseEntry {
        path: "/bin",
        needed_by: "POSIX shell (/bin/sh) used by the staged entry wrapper and base executables on UNIT_PATH",
    },
    BaseEntry {
        path: "/sbin",
        needed_by: "system executables directory on UNIT_PATH",
    },
    BaseEntry {
        path: "/lib",
        needed_by: "core shared libraries required by dynamically linked tools on UNIT_PATH",
    },
    BaseEntry {
        path: "/lib64",
        needed_by: "ELF dynamic loader (/lib64/ld-linux-x86-64.so.2) required to exec dynamically linked binaries",
    },
    BaseEntry {
        path: "/etc/ld.so.cache",
        needed_by: "dynamic linker cache read by ld.so and dlopen to resolve shared libraries including libpython and libcuda.so.1",
    },
    BaseEntry {
        path: "/etc/localtime",
        needed_by: "system timezone file read by glibc time routines and Python's time module",
    },
    BaseEntry {
        path: "/etc/nsswitch.conf",
        needed_by: "glibc name-service switch configuration consulted by libc and Python runtime lookups",
    },
];

/// The node of one of NVIDIA's cards is this and the card's minor number.
const CARD: &str = "/dev/nvidia";
/// The control nodes of their driver, one of each on a machine whatever the number of its cards.
const CARD_CONTROL: [&str; 2] = ["/dev/nvidiactl", "/dev/nvidia-uvm"];

/// The empty read-only root tmpfs every job unit starts from (`TemporaryFileSystem=/:ro`).
const EMPTY_ROOT: &str = "/:ro";

/// Empty read-only private runtime directories on every job unit (plain or card). None carries an
/// ignore-missing prefix: if the service manager refuses any of them, `systemd-run` fails and the
/// unit does not start.
const PRIVATE_RUN_MOUNTS: &[&str] = &["/run:ro", "/var/run:ro"];

/// Empty private `/dev/shm` for a plain unit (read-only, overriding `PrivateDevices=yes`'s bind
/// mount of host `/dev/shm` so scratch remains the one writable place).
const PLAIN_SHM_MOUNT: &str = "/dev/shm:ro";

/// Empty private `/dev/shm` for a card unit (`mode=1777,nosuid,nodev` for CUDA / POSIX shared
/// memory, since card units do not set `PrivateDevices=yes`).
const CARD_SHM_MOUNT: &str = "/dev/shm:mode=1777,nosuid,nodev";

/// Subdirectory inside a card unit's own scratch holding its compiled CUDA kernels.
const KERNEL_CACHE_DIR: &str = "cuda-cache";

/// Environment variable telling the CUDA driver where to keep compiled kernels.
const KERNEL_CACHE_ENV: &str = "CUDA_CACHE_PATH";

/// Trigger kind for a separate host recorder service.
///
/// `<unit>.service` wires `OnSuccess=` and `OnFailure=` to two distinct transient services so each
/// recorder service has exactly one termination trigger source (`OnSuccessOf=` or `OnFailureOf=`).
/// Systemd 262 skips `MONITOR_*` environment propagation whenever a handler unit sees more than
/// one entry across `OnSuccessOf` and `OnFailureOf`, even when both refer to the same unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecorderTrigger {
    OnSuccess,
    OnFailure,
}

impl RecorderTrigger {
    const ALL: [Self; 2] = [Self::OnSuccess, Self::OnFailure];

    const fn suffix(self) -> &'static str {
        match self {
            Self::OnSuccess => "record-ok",
            Self::OnFailure => "record-fail",
        }
    }

    const fn unit_property(self) -> &'static str {
        match self {
            Self::OnSuccess => "OnSuccess",
            Self::OnFailure => "OnFailure",
        }
    }

    fn unit_base(self, unit: &str) -> String {
        format!("{unit}-{}", self.suffix())
    }

    fn service_name(self, unit: &str) -> String {
        format!("{}.service", self.unit_base(unit))
    }

    fn trigger_property(self, unit: &str) -> String {
        format!("{}={}", self.unit_property(), self.service_name(unit))
    }
}

/// Run by the manager in its own host-view oneshot service (`<unit>-record-ok.service` on
/// `OnSuccess=` or `<unit>-record-fail.service` on `OnFailure=`), after the job unit's whole
/// cgroup is empty: writes the release evidence once. Its first line is the job unit's invocation
/// id (`MONITOR_INVOCATION_ID`), padded to an id; then the facts systemd propagated.
const RECORDER: &str = r#"set -eu
dir=$1
unit=$2
inv=${MONITOR_INVOCATION_ID:?}
next="$dir/.$unit.release.$$"
umask 022
{
  printf '01%s00000000000000000000000000000000\n' "$inv"
  printf 'result %s\ncode %s\nstatus %s\nrecorded_ms %s\n' \
    "${MONITOR_SERVICE_RESULT-}" "${MONITOR_EXIT_CODE-}" "${MONITOR_EXIT_STATUS-}" "$(date +%s%3N)"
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
        let scratch_before =
            fs::symlink_metadata(&request.scratch).map_err(|_| Error::Isolation)?;
        let caller_uid = own_uid()?;
        let owned_by_caller = scratch_before.is_dir() && scratch_before.uid() == caller_uid;
        let named = bind_paths(request)
            .chain(nodes(&request.bounds))
            .all(|path| safe(&path));
        if !scratch_before.is_dir() || !named || disk(&request.scratch)? > request.bounds.disk_bytes
        {
            return Err(Error::Isolation);
        }
        // When the caller just created the scratch (owned by us, private), prepare
        // `<scratch>/cuda-cache` before handing `scratch` to `uid`, leaving no race window.
        if owned_by_caller && scratch_before.mode() & 0o007 == 0 {
            let _ = KernelCache::prepare(request, caller_uid, uid);
        }
        given_to(&request.scratch, uid)?;
        let scratch = fs::symlink_metadata(&request.scratch).map_err(|_| Error::Isolation)?;
        let private = scratch.is_dir() && scratch.uid() == uid && scratch.mode() & 0o007 == 0;
        if !private {
            return Err(Error::Isolation);
        }
        if !owned_by_caller {
            let _ = KernelCache::prepare(request, uid, uid);
        }
        let owner_paths =
            check_owner_readable_paths(&self.owner_readable()).map_err(Error::Failed)?;
        check_bindable(bind_paths(request).chain(owner_paths)).map_err(Error::Failed)?;
        slice(plan)
    }

    /// Every step that fails says why. What the steps before it made is taken back first.
    fn arm(&self, plan: &Plan, recorder: &Path) -> Result<(), Error> {
        let armed = arming(plan, recorder, &self.owner_readable());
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
        if failed.status.is_none() || !matches!(still, Some("inactive" | "failed")) {
            return Err(Error::Unknown);
        }
        let paths = bind_paths(&plan.request).chain(self.owner_readable());
        if let Err(bind) = check_bindable(paths)
            && !failed.stderr.contains(&bind.stderr)
        {
            let detail = if failed.stderr.is_empty() {
                bind.stderr
            } else {
                format!("{}; {}", failed.stderr, bind.stderr)
            };
            return Err(Error::Failed(Failed::new(
                &failed.command,
                failed.status,
                &detail,
            )));
        }
        Err(Error::Failed(failed))
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, Error> {
        let service = format!("{}.service", plan.unit);
        let shown = "LoadState,ActiveState,Result,InvocationID,ExecMainCode,ExecMainStatus";
        let state = show(&service, shown)?;
        let field = |name: &str| state.get(name).map_or("", String::as_str);
        if field("LoadState") != "loaded" {
            return Ok(Observation::Unknown);
        }
        let trigger = match field("ActiveState") {
            "failed" => RecorderTrigger::OnFailure,
            "inactive" => RecorderTrigger::OnSuccess,
            _ => return Ok(Observation::Live),
        };
        let started = micros(&service, "InactiveExitTimestamp")?;
        let ended = micros(&service, "InactiveEnterTimestamp")?;
        if started == 0 || ended < started {
            return Ok(Observation::Unknown);
        }
        if !slice_empty(plan)? || recorder_busy(&trigger.service_name(&plan.unit))? {
            return Ok(Observation::Live);
        }
        let cutoff = micros(
            &format!("{}-cutoff.service", plan.unit),
            "InactiveExitTimestamp",
        )?;
        let exit = if field("ExecMainCode") == "1" {
            field("ExecMainStatus").parse().ok()
        } else {
            None
        };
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

    fn set_owner_readable(&self, paths: Vec<PathBuf>) {
        *self
            .owner_readable
            .write()
            .unwrap_or_else(|e| e.into_inner()) = paths;
    }
}

/// Every unit `isolate` and `arm` made: triggers before their services, services before the slice.
fn armed_units(plan: &Plan) -> [String; 8] {
    let unit = &plan.unit;
    let [ok, failed] = RecorderTrigger::ALL.map(|trigger| trigger.unit_base(unit));
    [
        format!("{unit}.path"),
        format!("{unit}-cutoff.timer"),
        format!("{ok}.path"),
        format!("{failed}.path"),
        format!("{unit}.service"),
        format!("{ok}.service"),
        format!("{failed}.service"),
        format!("{unit}.slice"),
    ]
}

fn slice(plan: &Plan) -> Result<(), Error> {
    run("busctl", &slice_call(plan))
        .map(drop)
        .map_err(Error::Failed)
}

fn arming(plan: &Plan, recorder: &Path, owner_readable: &[PathBuf]) -> Result<(), Failed> {
    if !safe(recorder) {
        let why = "the manager's property syntax does not take this path as written";
        return Err(step(&format!("arm in {}", recorder.display()), why));
    }
    let owner_paths = check_owner_readable_bindable(owner_readable, recorder)?;
    let stop = timing::stop(plan.request.bounds.grace_ms);
    let service_args = held_service(
        plan,
        recorder,
        stop.timeout_ms,
        &KernelCache::for_plan(plan),
        &owner_paths,
    );
    for (name, script) in [("record", RECORDER), ("cutoff", CUTOFF)] {
        let path = recorder.join(format!("{}.{name}.sh", plan.unit));
        let failed =
            |error: std::io::Error| step(&format!("write {}", path.display()), &error.to_string());
        let mut file = File::create_new(&path).map_err(failed)?;
        file.write_all(script.as_bytes()).map_err(failed)?;
    }
    run("systemd-run", &service_args)?;
    for trigger in RecorderTrigger::ALL {
        run("systemd-run", &recorder_service(plan, recorder, trigger))?;
    }
    let at = plan.term.0.saturating_sub(stop.margin_ms);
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

fn now_ms() -> Option<u64> {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(since.as_millis()).ok()
}

/// A path the manager's property syntax takes as written: no space, quote, `$`, `%` or `:`.
fn safe(path: &Path) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"/._-".contains(&b);
    path.to_str().is_some_and(|text| text.bytes().all(plain))
}

/// The host paths of [`MACHINE_BASE`], bound read-only into every job unit.
fn base_paths() -> impl Iterator<Item = PathBuf> {
    MACHINE_BASE.iter().map(|entry| PathBuf::from(entry.path))
}

fn bind_paths(request: &Request) -> impl Iterator<Item = PathBuf> + '_ {
    base_paths()
        .chain(readable(request))
        .chain([request.scratch.clone()])
}

fn bind_error(path: &Path, reason: impl std::fmt::Display) -> Failed {
    let path = path.display();
    step(
        &format!("bind {path}"),
        &format!("named path {path} cannot be bound: {reason}"),
    )
}

// Follow symlinks here, as systemd does for BindReadOnlyPaths and BindPaths.
fn check_bindable(paths: impl IntoIterator<Item = impl AsRef<Path>>) -> Result<(), Failed> {
    for path in paths {
        fs::metadata(&path).map_err(|err| bind_error(path.as_ref(), err))?;
    }
    Ok(())
}

fn check_owner_readable_paths(paths: &[PathBuf]) -> Result<Vec<PathBuf>, Failed> {
    let mut checked = Vec::with_capacity(paths.len());
    let mut seen = std::collections::BTreeSet::new();
    for path in paths {
        if !is_absolute_plain(path) || !safe(path) {
            return Err(bind_error(
                path,
                "owner-named path must be a safe absolute path",
            ));
        }
        if seen.insert(path) {
            checked.push(path.components().collect());
        }
    }
    Ok(checked)
}

fn check_owner_readable_bindable(
    owner_readable: &[PathBuf],
    recorder: &Path,
) -> Result<Vec<PathBuf>, Failed> {
    let checked = check_owner_readable_paths(owner_readable)?;
    check_bindable(&checked)?;
    let resolve = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let canonical_recorder = resolve(recorder);
    for path in &checked {
        if !apart(recorder, path) || !apart(&canonical_recorder, &resolve(path)) {
            return Err(bind_error(
                path,
                "overlaps the unit's private recorder directory",
            ));
        }
    }
    Ok(checked)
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

fn held_service(
    plan: &Plan,
    recorder: &Path,
    timeout_ms: u64,
    cache: &KernelCache,
    owner_readable: &[PathBuf],
) -> Vec<String> {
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
    let sockets = SocketWall::for_bounds(&request.bounds);
    let properties = walls(plan, sockets, timeout_ms)
        .into_iter()
        .chain(unit_view(plan, sockets, owner_readable))
        .chain(cache.property());
    args.extend(properties.map(|property| format!("--property={property}")));
    args.push("--".to_string());
    args.push(request.mirror.join(&request.entry).display().to_string());
    args.extend(request.args.iter().cloned());
    args
}

/// A rejected cache must leave the job usable without CUDA_CACHE_PATH.
#[derive(Clone, Debug, PartialEq, Eq)]
enum KernelCache {
    None,
    InScratch(PathBuf),
}

impl KernelCache {
    fn checked_scratch(request: &Request, uid: u32) -> Option<(PathBuf, fs::Metadata)> {
        if request.bounds.device.is_none() {
            return None;
        }
        if !is_absolute_plain(&request.scratch) || !safe(&request.scratch) {
            return None;
        }
        if request
            .outputs
            .iter()
            .any(|output| output.starts_with(KERNEL_CACHE_DIR))
        {
            return None;
        }
        let path = request.scratch.join(KERNEL_CACHE_DIR);
        if path.parent() != Some(request.scratch.as_path()) || !safe(&path) {
            return None;
        }
        let scratch = fs::symlink_metadata(&request.scratch).ok()?;
        (scratch.is_dir() && scratch.uid() == uid && scratch.mode() & 0o007 == 0)
            .then_some((path, scratch))
    }

    fn prepare(request: &Request, expected_scratch_uid: u32, unit_uid: u32) -> Self {
        let Some((cache_path, _)) = Self::checked_scratch(request, expected_scratch_uid) else {
            return Self::None;
        };
        match fs::DirBuilder::new().mode(0o700).create(&cache_path) {
            Ok(()) => {
                if Self::set_permissions(&cache_path, unit_uid).is_err() {
                    let _ = fs::remove_dir(&cache_path);
                    return Self::None;
                }
            }
            // Never chmod or chown an existing entry. Verify it from scratch below.
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => return Self::None,
        }
        Self::verified(request, expected_scratch_uid, unit_uid)
    }

    fn set_permissions(cache_path: &Path, unit_uid: u32) -> std::io::Result<()> {
        let made = fs::symlink_metadata(cache_path)?;
        if !made.is_dir() {
            return Err(std::io::Error::other("kernel cache is not a directory"));
        }
        fs::set_permissions(cache_path, fs::Permissions::from_mode(0o700))?;
        if made.uid() != unit_uid {
            lchown(cache_path, Some(unit_uid), None)?;
        }
        Ok(())
    }

    fn for_plan(plan: &Plan) -> Self {
        if plan.request.bounds.device.is_none() {
            return Self::None;
        }
        let Ok(uid) = account_uid(&plan.request.account) else {
            return Self::None;
        };
        Self::verified(&plan.request, uid, uid)
    }

    fn verified(request: &Request, expected_scratch_uid: u32, expected_cache_uid: u32) -> Self {
        let Some((cache_path, scratch_meta)) = Self::checked_scratch(request, expected_scratch_uid)
        else {
            return Self::None;
        };
        let Ok(cache_meta) = fs::symlink_metadata(&cache_path) else {
            return Self::None;
        };
        if !cache_meta.is_dir()
            || cache_meta.uid() != expected_cache_uid
            || (cache_meta.mode() & 0o7777) != 0o700
            || cache_meta.dev() != scratch_meta.dev()
            || cache_meta.ino() == scratch_meta.ino()
        {
            return Self::None;
        }
        let (Ok(scratch_canon), Ok(cache_canon)) = (
            fs::canonicalize(&request.scratch),
            fs::canonicalize(&cache_path),
        ) else {
            return Self::None;
        };
        if cache_canon != scratch_canon.join(KERNEL_CACHE_DIR) {
            return Self::None;
        }
        Self::InScratch(cache_path)
    }

    fn property(&self) -> Option<String> {
        match self {
            Self::None => None,
            Self::InScratch(path) => {
                Some(format!("Environment={KERNEL_CACHE_ENV}={}", path.display()))
            }
        }
    }
}

/// CUDA requires AF_UNIX for cuInit (otherwise error 304 on systemd 262).
/// It needs private writable /dev/shm but no host driver or daemon sockets.
#[derive(Clone, Copy)]
enum SocketWall {
    Closed,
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
            // systemd-run 262 parses "none" as an unknown family. Use the empty allow list.
            Self::Closed => "RestrictAddressFamilies=",
            Self::LocalForCard => "RestrictAddressFamilies=AF_UNIX",
        }
    }
}

/// `ProtectSystem=strict` is intentionally omitted: in systemd's `setup_namespace()`,
/// `ProtectSystem=strict` puts `MountMode::READONLY` (13) on `/`, which sorts before
/// `MountMode::TMPFS` (17) and causes `drop_duplicates()` to drop `TemporaryFileSystem=/:ro`.
/// With `TemporaryFileSystem=/:ro`, `/` is remounted read-only non-recursively while every base
/// and order read-only entry uses `BindReadOnlyPaths=`.
fn unit_view(plan: &Plan, sockets: SocketWall, owner_readable: &[PathBuf]) -> Vec<String> {
    let request = &plan.request;
    let mut view = vec![format!("TemporaryFileSystem={EMPTY_ROOT}")];
    view.extend(words([
        "MountAPIVFS=yes",
        "BindLogSockets=no",
        "ProtectProc=invisible",
        "ProtectKernelTunables=yes",
        "ProtectKernelModules=yes",
        "ProtectControlGroups=yes",
        "PrivateIPC=yes",
    ]));
    for mount in PRIVATE_RUN_MOUNTS {
        view.push(format!("TemporaryFileSystem={mount}"));
    }
    let shm = match sockets {
        SocketWall::Closed => PLAIN_SHM_MOUNT,
        SocketWall::LocalForCard => CARD_SHM_MOUNT,
    };
    view.push(format!("TemporaryFileSystem={shm}"));
    view.extend(device_walls(&request.bounds));
    if matches!(sockets, SocketWall::LocalForCard) {
        // /dev/log may be a socket node rather than a symlink into our empty /run.
        view.push("InaccessiblePaths=-/dev/log".to_string());
    }
    let base = MACHINE_BASE.iter().map(|entry| Path::new(entry.path));
    view.extend(
        base.chain(owner_readable.iter().map(PathBuf::as_path))
            .map(|path| format!("BindReadOnlyPaths={}", path.display())),
    );
    view.push(format!("BindPaths={}", request.scratch.display()));
    view.extend(readable(request).map(|path| format!("BindReadOnlyPaths={}", path.display())));
    view
}

fn walls(plan: &Plan, sockets: SocketWall, timeout_ms: u64) -> Vec<String> {
    let bounds = &plan.request.bounds;
    let mut walls = words([
        "ExitType=cgroup",
        "KillMode=control-group",
        "KillSignal=SIGTERM",
        "SendSIGKILL=yes",
        "MemorySwapMax=0",
        "PrivateNetwork=yes",
        "IPAddressDeny=any",
        sockets.address_families(),
        "NoNewPrivileges=yes",
        "RestrictSUIDSGID=yes",
        "CapabilityBoundingSet=",
        "UMask=0077",
    ]);
    walls.extend([
        format!("TimeoutStopSec={timeout_ms}ms"),
        format!("MemoryMax={}", bounds.memory_bytes),
        format!("TasksMax={}", bounds.tasks),
        format!("LimitFSIZE={}", bounds.disk_bytes),
    ]);
    walls.extend(RecorderTrigger::ALL.map(|trigger| trigger.trigger_property(&plan.unit)));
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

// On systemd 262 neither + nor ! escapes a service's bind mounts. A + prefix also
// clears MountAPIVFS, causing 226/NAMESPACE with an empty root. Keep host scripts
// in their own services outside both the job's mount view and its slice.
fn host_service(
    plan: &Plan,
    recorder: &Path,
    name: String,
    trigger: impl IntoIterator<Item = String>,
    script: &str,
) -> Vec<String> {
    let mut args = vec![format!("--unit={name}")];
    args.extend(trigger);
    args.extend([
        "--property=Type=oneshot".to_string(),
        "--expand-environment=no".to_string(),
        "--".to_string(),
        "/bin/sh".to_string(),
    ]);
    args.extend([
        format!("{}/{}.{script}.sh", recorder.display(), plan.unit),
        recorder.display().to_string(),
        plan.unit.clone(),
    ]);
    args
}

fn recorder_service(plan: &Plan, recorder: &Path, trigger: RecorderTrigger) -> Vec<String> {
    let path = format!(
        "{}/{}.{}.exec",
        recorder.display(),
        plan.unit,
        trigger.suffix()
    );
    host_service(
        plan,
        recorder,
        trigger.unit_base(&plan.unit),
        [format!("--path-property=PathExists={path}")],
        "record",
    )
}

fn cutoff_timer(plan: &Plan, recorder: &Path, after_ms: u64) -> Vec<String> {
    host_service(
        plan,
        recorder,
        format!("{}-cutoff", plan.unit),
        [
            format!("--on-active={after_ms}ms"),
            "--timer-property=AccuracySec=1us".to_string(),
        ],
        "cutoff",
    )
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

fn get_property(unit: &str, property: &str) -> Result<String, Error> {
    let path = object_path(unit);
    let interface = "org.freedesktop.systemd1.Unit";
    run(
        "busctl",
        &words(["get-property", SYSTEMD, &path, interface, property]),
    )
    .map_err(|_| Error::Unknown)
}

fn micros(unit: &str, property: &str) -> Result<u64, Error> {
    get_property(unit, property)?
        .trim()
        .strip_prefix("t ")
        .and_then(|value| value.parse().ok())
        .ok_or(Error::Unknown)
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

/// True while the triggered host recorder service is still queued or running.
fn recorder_busy(unit: &str) -> Result<bool, Error> {
    let state = show(unit, "LoadState,ActiveState")?;
    if state.get("LoadState").map(String::as_str) != Some("loaded") {
        return Ok(false);
    }
    if !matches!(
        state.get("ActiveState").map(String::as_str),
        Some("inactive" | "failed")
    ) {
        return Ok(true);
    }
    Ok(unit_job_id(unit)? != 0)
}

/// The pending systemd job id from `org.freedesktop.systemd1.Unit.Job` (`(uo)`), or 0 when idle.
fn unit_job_id(unit: &str) -> Result<u32, Error> {
    parse_unit_job_id(&get_property(unit, "Job")?).ok_or(Error::Unknown)
}

fn parse_unit_job_id(output: &str) -> Option<u32> {
    output
        .trim()
        .strip_prefix("(uo) ")?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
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
    Vec::from(items.map(String::from))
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
    #[cfg(test)]
    tests::STAND_INS.with_borrow(|folder| {
        command.env("PATH", folder.as_ref().expect("a controlled manager"));
    });
    let line = || told(program, args);
    let out = {
        #[cfg(test)]
        let _stand_in_exec = tests::STAND_IN_EXEC_LOCK
            .read()
            .unwrap_or_else(|e| e.into_inner());
        command.output()
    }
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
    // Show the executable after `--`, never its arguments.
    let visible = args
        .iter()
        .position(|arg| arg == "--")
        .map_or(args.len(), |delimiter| (delimiter + 2).min(args.len()));
    for arg in &args[..visible] {
        line.push(' ');
        line.push_str(&quoted(arg));
    }
    match args.len() - visible {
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

#[cfg(test)]
mod tests;
