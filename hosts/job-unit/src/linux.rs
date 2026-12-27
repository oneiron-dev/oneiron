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

use crate::check::device_path;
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

/// Host socket node inside `/dev` closed on a card unit (when `/dev/log` is a real socket node
/// rather than a symlink into the empty `/run`).
const CARD_CLOSED_IN_DEV: &[&str] = &["/dev/log"];

/// Host paths under `/run` explicitly given back to a card unit by name, read-only, because the
/// card proof showed the driver needs them. Empty: the third card proof (25 Dec 03:47, RTX 4090,
/// systemd 262) showed CUDA's steps need neither `/run/nvidia-persistenced` nor
/// `/run/ssh-unix-local`.
const CARD_DRIVER_RUN_PATHS: &[&str] = &[];

/// Subdirectory inside a card unit's own scratch holding its compiled CUDA kernels.
const KERNEL_CACHE_DIR: &str = "cuda-cache";

/// Environment variable telling the CUDA driver where to keep compiled kernels.
const KERNEL_CACHE_ENV: &str = "CUDA_CACHE_PATH";

/// Where an `Exec*` line or host act runs with respect to the job unit's mount-namespace view.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActPlacement {
    InsideUnitView,
    OutsideUnitView,
}

/// One `Exec*` line or host act written by `host-job-unit` into any systemd unit.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct UnitAct {
    name: &'static str,
    unit_suffix: &'static str,
    directive: &'static str,
    placement: ActPlacement,
    needs: &'static str,
}

/// Complete sweep of every `Exec*` line and host act written by `host-job-unit`.
///
/// Only the job's own entry runs inside the job unit's mount view (`TemporaryFileSystem=/:ro` +
/// `MountAPIVFS=yes` + named binds). Every host act (the recorder on success/failure and the
/// cutoff) runs in its own separate transient host service outside the job unit's mount view and
/// slice: in systemd 262, neither `+` nor `!` skips `TemporaryFileSystem=` or
/// `BindPaths=`/`BindReadOnlyPaths=`, and `+` clears `MountAPIVFS=yes` while keeping
/// `TemporaryFileSystem=/:ro`, causing `setup_namespace()` to fail with `226/NAMESPACE`.
#[cfg_attr(not(test), allow(dead_code))]
const UNIT_ACTS: &[UnitAct] = &[
    UnitAct {
        name: "job-entry",
        unit_suffix: ".service",
        directive: "ExecStart",
        placement: ActPlacement::InsideUnitView,
        needs: "order entry, pinned inputs, scratch, device/kernel views, MACHINE_BASE, and any Owner-named readable paths",
    },
    UnitAct {
        name: "recorder-on-success",
        unit_suffix: "-record-ok.service",
        directive: "ExecStart (separate host oneshot unit triggered by OnSuccess= on <unit>.service)",
        placement: ActPlacement::OutsideUnitView,
        needs: "host /bin/sh, date, sync, ln, rm, private recorder directory, and systemd MONITOR_* env from single trigger OnSuccessOf=<unit>.service",
    },
    UnitAct {
        name: "recorder-on-failure",
        unit_suffix: "-record-fail.service",
        directive: "ExecStart (separate host oneshot unit triggered by OnFailure= on <unit>.service)",
        placement: ActPlacement::OutsideUnitView,
        needs: "host /bin/sh, date, sync, ln, rm, private recorder directory, and systemd MONITOR_* env from single trigger OnFailureOf=<unit>.service",
    },
    UnitAct {
        name: "cutoff",
        unit_suffix: "-cutoff.service",
        directive: "ExecStart (separate host oneshot unit triggered by <unit>-cutoff.timer)",
        placement: ActPlacement::OutsideUnitView,
        needs: "host /bin/sh, date, sync, ln, rm, systemctl, and private recorder directory",
    },
];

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

/// Builder for a separate transient host-act unit (`Type=oneshot`) that runs strictly outside the
/// job unit's mount-namespace view and slice. By construction it carries no `TemporaryFileSystem=`,
/// `BindPaths=`, `BindReadOnlyPaths=`, `MountAPIVFS=`, `--uid`, or `--slice`.
struct HostActUnit {
    unit_base: String,
    trigger_args: Vec<String>,
    script: String,
    dir: String,
    job_unit: String,
}

impl HostActUnit {
    fn into_systemd_run_args(self) -> Vec<String> {
        let mut args = vec![format!("--unit={}", self.unit_base)];
        args.extend(self.trigger_args);
        args.extend([
            "--property=Type=oneshot".to_string(),
            "--expand-environment=no".to_string(),
            "--".to_string(),
            "/bin/sh".to_string(),
            self.script,
            self.dir,
            self.job_unit,
        ]);
        args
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
        let named = base_paths()
            .chain(readable(request))
            .chain([request.scratch.clone()])
            .chain(nodes(&request.bounds))
            .all(|path| safe(&path));
        if !scratch_before.is_dir() || !named || disk(&request.scratch)? > request.bounds.disk_bytes
        {
            return Err(Error::Isolation);
        }
        // When the caller just created the scratch (owned by us, private), prepare
        // `<scratch>/cuda-cache` before handing `scratch` to `uid`, leaving no race window.
        if owned_by_caller && scratch_before.mode() & 0o007 == 0 {
            let _ = KernelCache::prepare(request, uid, true);
        }
        given_to(&request.scratch, uid)?;
        let scratch = fs::symlink_metadata(&request.scratch).map_err(|_| Error::Isolation)?;
        let private = scratch.is_dir() && scratch.uid() == uid && scratch.mode() & 0o007 == 0;
        if !private {
            return Err(Error::Isolation);
        }
        if !owned_by_caller {
            let _ = KernelCache::prepare(request, uid, false);
        }
        let owner_paths =
            check_owner_readable_paths(&self.owner_readable()).map_err(Error::Failed)?;
        check_bindable(
            base_paths()
                .chain(readable(request))
                .chain([request.scratch.clone()])
                .chain(owner_paths),
        )
        .map_err(Error::Failed)?;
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
        if failed.status.is_some() && matches!(still, Some("inactive" | "failed")) {
            let failed = match check_bindable(
                base_paths()
                    .chain(readable(&plan.request))
                    .chain([plan.request.scratch.clone()])
                    .chain(self.owner_readable()),
            ) {
                Err(bind_err) if !failed.stderr.contains(&bind_err.stderr) => {
                    let detail = if failed.stderr.is_empty() {
                        bind_err.stderr
                    } else {
                        format!("{}; {}", failed.stderr, bind_err.stderr)
                    };
                    Failed::new(&failed.command, failed.status, &detail)
                }
                _ => failed,
            };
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
        let recorder_trigger = match field("ActiveState") {
            "failed" => RecorderTrigger::OnFailure,
            _ => RecorderTrigger::OnSuccess,
        };
        if recorder_busy(&recorder_trigger.service_name(&plan.unit))? {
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

    fn set_owner_readable(&self, paths: Vec<PathBuf>) {
        match self.owner_readable.write() {
            Ok(mut guard) => *guard = paths,
            Err(poisoned) => *poisoned.into_inner() = paths,
        }
    }
}

/// Every unit `isolate` and `arm` made: triggers before their services, services before the slice.
fn armed_units(plan: &Plan) -> [String; 8] {
    [
        ".path",
        "-cutoff.timer",
        "-record-ok.path",
        "-record-fail.path",
        ".service",
        "-record-ok.service",
        "-record-fail.service",
        ".slice",
    ]
    .map(|kind| format!("{}{kind}", plan.unit))
}

/// The last step of `isolate`: the manager starts the slice with the bounds of the whole tree.
fn slice(plan: &Plan) -> Result<(), Error> {
    run("busctl", &slice_call(plan))
        .map(drop)
        .map_err(Error::Failed)
}

/// The steps of `arm`, in their order; the first that fails says why.
fn arming(plan: &Plan, recorder: &Path, owner_readable: &[PathBuf]) -> Result<(), Failed> {
    if !safe(recorder) {
        let why = "the manager's property syntax does not take this path as written";
        return Err(step(&format!("arm in {}", recorder.display()), why));
    }
    let owner_paths = check_owner_readable_bindable(owner_readable, recorder)?;
    let service_args = held_service_with_owner_readable(
        plan,
        recorder,
        SocketWall::for_bounds(&plan.request.bounds),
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

/// The host paths of [`MACHINE_BASE`], bound read-only into every job unit.
fn base_paths() -> impl Iterator<Item = PathBuf> {
    MACHINE_BASE.iter().map(|entry| PathBuf::from(entry.path))
}

/// Checks that every named host path to be bound exists and can be stat'd (following symlinks as
/// systemd's `BindReadOnlyPaths=`/`BindPaths=` do). Any path that cannot be bound refuses the start
/// and says the path.
fn check_bindable(paths: impl IntoIterator<Item = PathBuf>) -> Result<(), Failed> {
    for path in paths {
        if let Err(error) = fs::metadata(&path) {
            return Err(step(
                &format!("bind {}", path.display()),
                &format!("named path {} cannot be bound: {error}", path.display()),
            ));
        }
    }
    Ok(())
}

/// Normalizes an Owner-named host path and verifies it is a safe absolute plain path (never `/`,
/// never relative or `..`, never holding systemd syntax metacharacters). Refuses the start and
/// names the path if it cannot be bound.
fn check_owner_readable_path(path: &Path) -> Result<PathBuf, Failed> {
    if !crate::check::is_absolute_plain(path) || !safe(path) {
        return Err(step(
            &format!("bind {}", path.display()),
            &format!(
                "named path {} cannot be bound: owner-named path must be a safe absolute path",
                path.display()
            ),
        ));
    }
    Ok(path.components().collect())
}

/// Validates, normalizes, and deduplicates every Owner-named host path in order.
fn check_owner_readable_paths(owner_readable: &[PathBuf]) -> Result<Vec<PathBuf>, Failed> {
    let mut checked = Vec::with_capacity(owner_readable.len());
    let mut seen = std::collections::BTreeSet::new();
    for path in owner_readable {
        let normalized = check_owner_readable_path(path)?;
        if seen.insert(normalized.clone()) {
            checked.push(normalized);
        }
    }
    Ok(checked)
}

/// Verifies every Owner-named host path can be bound on this host right now: valid syntax, exists
/// on the host filesystem (`check_bindable`), and does not overlap the private recorder directory.
/// Refuses the start naming the offending path on any violation.
fn check_owner_readable_bindable(
    owner_readable: &[PathBuf],
    recorder: &Path,
) -> Result<Vec<PathBuf>, Failed> {
    let checked = check_owner_readable_paths(owner_readable)?;
    check_bindable(checked.iter().cloned())?;
    let canonical_recorder = recorder
        .canonicalize()
        .unwrap_or_else(|_| recorder.to_path_buf());
    for normalized in &checked {
        let canonical = normalized
            .canonicalize()
            .unwrap_or_else(|_| normalized.clone());
        if recorder.starts_with(normalized)
            || normalized.starts_with(recorder)
            || canonical_recorder.starts_with(&canonical)
            || canonical.starts_with(&canonical_recorder)
        {
            return Err(step(
                &format!("bind {}", normalized.display()),
                &format!(
                    "named path {} cannot be bound: overlaps the unit's private recorder directory",
                    normalized.display()
                ),
            ));
        }
    }
    Ok(checked)
}

/// Read-only bind properties for the extra host paths named by the machine's Owner
/// (`machine.unit_readable_paths`). Called by [`unit_view_with_owner_readable`] and nothing else.
/// Emits no `-` ignore-missing prefix so any path the manager refuses fails the start and names
/// the path; emits nothing when `owner_readable` is empty (row 1's view).
fn owner_readable_binds(owner_readable: &[PathBuf]) -> impl Iterator<Item = String> + '_ {
    owner_readable
        .iter()
        .map(|path| format!("BindReadOnlyPaths={}", path.display()))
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
    held_service_with(
        plan,
        recorder,
        SocketWall::for_bounds(&plan.request.bounds),
        &KernelCache::for_plan(plan),
    )
}

fn held_service_with(
    plan: &Plan,
    recorder: &Path,
    sockets: SocketWall,
    cache: &KernelCache,
) -> Vec<String> {
    held_service_with_owner_readable(plan, recorder, sockets, cache, &[])
}

fn held_service_with_owner_readable(
    plan: &Plan,
    recorder: &Path,
    sockets: SocketWall,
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
    let properties = walls_with_sockets(plan, recorder, sockets)
        .into_iter()
        .chain(unit_view_with_owner_readable(plan, sockets, owner_readable))
        .chain(cache.property());
    args.extend(properties.map(|property| format!("--property={property}")));
    args.push("--".to_string());
    args.push(request.mirror.join(&request.entry).display().to_string());
    args.extend(request.args.iter().cloned());
    args
}

/// Host-verified CUDA kernel cache policy for a unit.
///
/// `InScratch(PathBuf)` is constructed only by [`KernelCache::verified_with_scratch_uid`], which
/// proves:
/// - the unit names a card (`bounds.device.is_some()`);
/// - `request.scratch` is an absolute plain `safe` directory with no other-access bits and no
///   declared output colliding with `cuda-cache`;
/// - `<request.scratch>/cuda-cache` is a real directory (never a symlink) on the same filesystem as
///   `request.scratch`, canonicalizing strictly to `<scratch>/cuda-cache`, with exact mode `0700`
///   and owned by the unit's account.
///
/// Any other state — a unit that names no card, or a folder that could not be made, is missing,
/// foreign, symlinked, wrong-mode, or outside the unit's scratch — collapses to `None`, so the unit
/// starts with no `CUDA_CACHE_PATH` (and never with a path outside its scratch).
#[derive(Clone, Debug, PartialEq, Eq)]
enum KernelCache {
    None,
    InScratch(PathBuf),
}

impl KernelCache {
    fn eligible_cache_path(request: &Request) -> Option<PathBuf> {
        if request.bounds.device.is_none() {
            return None;
        }
        if !crate::check::is_absolute_plain(&request.scratch) || !safe(&request.scratch) {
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
        Some(path)
    }

    /// Host-side preparation of `<scratch>/cuda-cache` (mode `0700`, owned by `unit_uid`) before
    /// the unit starts. Never fails the unit: any creation, permission, or ownership failure, or
    /// any foreign/untrusted existing entry, leaves the cache unused (`KernelCache::None`).
    fn prepare(request: &Request, unit_uid: u32, scratch_owned_by_caller: bool) -> Self {
        let Some(cache_path) = Self::eligible_cache_path(request) else {
            return Self::None;
        };
        let expected_scratch_uid = if scratch_owned_by_caller {
            let Ok(caller_uid) = own_uid() else {
                return Self::None;
            };
            caller_uid
        } else {
            unit_uid
        };
        let Ok(scratch_meta) = fs::symlink_metadata(&request.scratch) else {
            return Self::None;
        };
        if !scratch_meta.is_dir()
            || scratch_meta.uid() != expected_scratch_uid
            || scratch_meta.mode() & 0o007 != 0
        {
            return Self::None;
        }
        match fs::DirBuilder::new().mode(0o700).create(&cache_path) {
            Ok(()) => {
                let setup = (|| -> std::io::Result<()> {
                    let made = fs::symlink_metadata(&cache_path)?;
                    if !made.is_dir() {
                        return Err(std::io::Error::other("kernel cache is not a directory"));
                    }
                    fs::set_permissions(&cache_path, fs::Permissions::from_mode(0o700))?;
                    if made.uid() != unit_uid {
                        lchown(&cache_path, Some(unit_uid), None)?;
                    }
                    Ok(())
                })();
                if setup.is_err() {
                    let _ = fs::remove_dir(&cache_path);
                    return Self::None;
                }
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                // Never adopt, chmod, or chown an existing entry: fall through to strict
                // verification. A foreign, symlinked, non-directory, or loose-mode entry is
                // rejected; an already host-prepared mode-0700 directory of `unit_uid` inside this
                // order's scratch is kept.
            }
            Err(_) => return Self::None,
        }
        Self::verified_with_scratch_uid(request, expected_scratch_uid, unit_uid)
    }

    fn for_plan(plan: &Plan) -> Self {
        if plan.request.bounds.device.is_none() {
            return Self::None;
        }
        let Ok(uid) = account_uid(&plan.request.account) else {
            return Self::None;
        };
        Self::verified(&plan.request, uid)
    }

    fn verified(request: &Request, unit_uid: u32) -> Self {
        Self::verified_with_scratch_uid(request, unit_uid, unit_uid)
    }

    fn verified_with_scratch_uid(
        request: &Request,
        expected_scratch_uid: u32,
        expected_cache_uid: u32,
    ) -> Self {
        let Some(cache_path) = Self::eligible_cache_path(request) else {
            return Self::None;
        };
        let Ok(scratch_meta) = fs::symlink_metadata(&request.scratch) else {
            return Self::None;
        };
        if !scratch_meta.is_dir()
            || scratch_meta.uid() != expected_scratch_uid
            || scratch_meta.mode() & 0o007 != 0
        {
            return Self::None;
        }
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

/// Device-side socket-file walls paired with `AF_UNIX` on a card unit: empty private `/run`,
/// `/var/run` and `/dev/shm` (`mode=1777,nosuid,nodev`), closed `/dev/log` inside `/dev`, and only
/// driver paths under `/run` proven needed (currently none).
#[derive(Clone, Copy)]
struct CardSocketView {
    run_mounts: &'static [&'static str],
    shm_mount: &'static str,
    closed_in_dev: &'static [&'static str],
    allow_under_run: &'static [&'static str],
}

impl CardSocketView {
    const fn standard() -> Self {
        Self {
            run_mounts: PRIVATE_RUN_MOUNTS,
            shm_mount: CARD_SHM_MOUNT,
            closed_in_dev: CARD_CLOSED_IN_DEV,
            allow_under_run: CARD_DRIVER_RUN_PATHS,
        }
    }
}

/// Socket family and socket-file policy of a unit: paired in one type so a unit never allows
/// `AF_UNIX` without also pairing empty private `/run`, `/var/run`, `/dev/shm` and closed
/// `/dev/log`.
#[derive(Clone, Copy)]
enum SocketWall {
    /// No card: empty allow list (no family at all, `AF_UNIX` included), empty read-only `/run`,
    /// `/var/run`, and `/dev/shm`.
    Closed,
    /// A named card: `AF_UNIX` alone, paired with [`CardSocketView`]. The second card proof
    /// (24 Dec 22:26, RTX 4090, systemd 262) showed `libcuda.so.1`'s `cuInit` returns
    /// `CUDA_ERROR_OPERATING_SYSTEM (304)` when `AF_UNIX` is blocked, and passes with
    /// `RestrictAddressFamilies=AF_UNIX` alone; the third card proof (25 Dec 03:47) showed CUDA
    /// needs neither `/run/nvidia-persistenced` nor `/run/ssh-unix-local`.
    LocalForCard(CardSocketView),
}

impl SocketWall {
    fn for_bounds(bounds: &Bounds) -> Self {
        if bounds.device.is_some() {
            Self::LocalForCard(CardSocketView::standard())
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
            // `unit_view` builds the root from nothing with empty private `/run`, `/var/run`, and
            // `/dev/shm`.
            Self::LocalForCard(_) => "RestrictAddressFamilies=AF_UNIX",
        }
    }

    fn run_mounts(self) -> &'static [&'static str] {
        match self {
            Self::Closed => PRIVATE_RUN_MOUNTS,
            Self::LocalForCard(view) => view.run_mounts,
        }
    }

    fn shm_mount(self) -> &'static str {
        match self {
            Self::Closed => PLAIN_SHM_MOUNT,
            Self::LocalForCard(view) => view.shm_mount,
        }
    }

    fn closed_in_dev(self) -> &'static [&'static str] {
        match self {
            Self::Closed => &[],
            Self::LocalForCard(view) => view.closed_in_dev,
        }
    }

    fn allow_under_run(self) -> &'static [&'static str] {
        match self {
            Self::Closed => &[],
            Self::LocalForCard(view) => view.allow_under_run,
        }
    }
}

fn inaccessible_paths(paths: &[&str]) -> String {
    let mut property = String::from("InaccessiblePaths=");
    for (index, path) in paths.iter().enumerate() {
        if index > 0 {
            property.push(' ');
        }
        property.push('-');
        property.push_str(path);
    }
    property
}

/// Builds the complete mount-namespace view of EVERY job unit — card or plain — from nothing.
///
/// Nothing of the host stands in the unit unless named by one of three sources:
/// - the empty root (`TemporaryFileSystem=/:ro`), kernel views (`MountAPIVFS=yes`,
///   `BindLogSockets=no`, `ProtectProc=invisible`, `ProtectKernelTunables=yes`,
///   `ProtectKernelModules=yes`, `ProtectControlGroups=yes`, `PrivateIPC=yes`), and empty private
///   `/run`, `/var/run`, and `/dev/shm`;
/// - the machine's read-only base ([`MACHINE_BASE`], bound by `BindReadOnlyPaths=`, no `-`);
/// - the order (entry and inputs read-only by `BindReadOnlyPaths=`, scratch read-write by
///   `BindPaths=`, no `-`, with any host-verified kernel cache inside scratch);
/// - the device (`PrivateDevices=yes` when none, or `DevicePolicy=closed` with `DeviceAllow` for
///   the named device's nodes, writable private `/dev/shm`, and closed `/dev/log`).
///
/// `ProtectSystem=strict` is intentionally omitted: in systemd's `setup_namespace()`,
/// `ProtectSystem=strict` puts `MountMode::READONLY` (13) on `/`, which sorts before
/// `MountMode::TMPFS` (17) and causes `drop_duplicates()` to drop `TemporaryFileSystem=/:ro`.
/// With `TemporaryFileSystem=/:ro`, `/` is remounted read-only non-recursively while every base
/// and order read-only entry uses `BindReadOnlyPaths=`.
fn unit_view(plan: &Plan, sockets: SocketWall) -> Vec<String> {
    unit_view_with_owner_readable(plan, sockets, &[])
}

fn unit_view_with_owner_readable(
    plan: &Plan,
    sockets: SocketWall,
    owner_readable: &[PathBuf],
) -> Vec<String> {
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
    view.extend(
        sockets
            .run_mounts()
            .iter()
            .map(|mount| format!("TemporaryFileSystem={mount}")),
    );
    view.push(format!("TemporaryFileSystem={}", sockets.shm_mount()));
    view.extend(device_walls(&request.bounds));
    if !sockets.closed_in_dev().is_empty() {
        view.push(inaccessible_paths(sockets.closed_in_dev()));
    }
    view.extend(
        sockets
            .allow_under_run()
            .iter()
            .map(|path| format!("BindReadOnlyPaths={path}")),
    );
    view.extend(
        MACHINE_BASE
            .iter()
            .map(|entry| format!("BindReadOnlyPaths={}", entry.path)),
    );
    view.extend(owner_readable_binds(owner_readable));
    view.push(format!("BindPaths={}", request.scratch.display()));
    view.extend(readable(request).map(|path| format!("BindReadOnlyPaths={}", path.display())));
    view
}

fn walls_with_sockets(plan: &Plan, _recorder: &Path, sockets: SocketWall) -> Vec<String> {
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
        format!("TimeoutStopSec={}ms", stop_ms(plan)),
        format!("MemoryMax={}", bounds.memory_bytes),
        format!("TasksMax={}", bounds.tasks),
        format!("LimitFSIZE={}", bounds.disk_bytes),
        RecorderTrigger::OnSuccess.trigger_property(&plan.unit),
        RecorderTrigger::OnFailure.trigger_property(&plan.unit),
    ]);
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

/// The `systemd-run` arguments of one held host recorder service, triggered by `OnSuccess=` or
/// `OnFailure=` on `<unit>.service` and running strictly outside the job unit's mount view.
fn recorder_service(plan: &Plan, recorder: &Path, trigger: RecorderTrigger) -> Vec<String> {
    let (dir, unit) = (recorder.display(), &plan.unit);
    let suffix = trigger.suffix();
    HostActUnit {
        unit_base: trigger.unit_base(unit),
        trigger_args: vec![format!(
            "--path-property=PathExists={dir}/{unit}.{suffix}.exec"
        )],
        script: format!("{dir}/{unit}.record.sh"),
        dir: dir.to_string(),
        job_unit: unit.clone(),
    }
    .into_systemd_run_args()
}

/// The `systemd-run` arguments of the cutoff timer, `after_ms` from now, running strictly outside
/// the job unit's mount view.
fn cutoff_timer(plan: &Plan, recorder: &Path, after_ms: u64) -> Vec<String> {
    let (dir, unit) = (recorder.display(), &plan.unit);
    HostActUnit {
        unit_base: format!("{unit}-cutoff"),
        trigger_args: vec![
            format!("--on-active={after_ms}ms"),
            "--timer-property=AccuracySec=1us".to_string(),
        ],
        script: format!("{dir}/{unit}.cutoff.sh"),
        dir: dir.to_string(),
        job_unit: unit.clone(),
    }
    .into_systemd_run_args()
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
    let path = object_path(unit);
    let interface = "org.freedesktop.systemd1.Unit";
    let out = run(
        "busctl",
        &words(["get-property", SYSTEMD, &path, interface, "Job"]),
    )
    .map_err(|_| Error::Unknown)?;
    parse_unit_job_id(&out).ok_or(Error::Unknown)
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

    thread_local! {
        /// The folder of this test's stand-ins for the host's programs: the one path `run` looks in.
        pub(super) static STAND_INS: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }

    // Even an unrelated fork can inherit a writable script descriptor until exec,
    // making the script busy (ETXTBSY). Commands may run together, but not during a write.
    pub(super) static STAND_IN_EXEC_LOCK: std::sync::RwLock<()> = std::sync::RwLock::new(());

    fn write_stand_in(path: &Path, body: &str) {
        let body = format!("#!/bin/sh\n{LOGGED}\n{body}\n");
        let _write = STAND_IN_EXEC_LOCK
            .write()
            .unwrap_or_else(|e| e.into_inner());
        fs::write(path, body).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn succeeds(command: &mut Command) -> bool {
        let _stand_in_exec = STAND_IN_EXEC_LOCK.read().unwrap_or_else(|e| e.into_inner());
        command.status().unwrap().success()
    }

    fn command_output(program: &str, args: &[&str]) -> std::process::Output {
        let _stand_in_exec = STAND_IN_EXEC_LOCK.read().unwrap_or_else(|e| e.into_inner());
        Command::new(program).args(args).output().unwrap()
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
        let own_invocation = "fedcba9876543210fedcba9876543210";
        let folder = dir.path().to_str().unwrap();
        // Without MONITOR_INVOCATION_ID (e.g. if systemd skipped propagation), the recorder must
        // fail rather than write its own service's INVOCATION_ID.
        let mut missing_monitor = Command::new("/bin/sh");
        missing_monitor.args(["-c", RECORDER, "recorder", folder, unit]);
        missing_monitor
            .env_remove("MONITOR_INVOCATION_ID")
            .env("INVOCATION_ID", own_invocation);
        assert!(!succeeds(&mut missing_monitor));
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            0,
            "failed recorder leaves nothing staged or written"
        );
        for result in ["timeout", "success"] {
            let mut recorder = Command::new("/bin/sh");
            recorder.args(["-c", RECORDER, "recorder", folder, unit]);
            recorder
                .env("INVOCATION_ID", own_invocation)
                .env("MONITOR_INVOCATION_ID", invocation)
                .env("MONITOR_SERVICE_RESULT", result)
                .env("MONITOR_EXIT_CODE", "exited")
                .env("MONITOR_EXIT_STATUS", "0");
            assert!(succeeds(&mut recorder));
        }
        let text = fs::read_to_string(dir.path().join(format!("{unit}.release"))).unwrap();
        let first = text.lines().next().unwrap();
        assert_eq!(crate::journal::id_of(first).ok(), release_of(invocation));
        assert!(text.contains("result timeout\n"), "written once: {text}");
        assert!(text.contains("code exited\n"), "records exit code: {text}");
        assert!(text.contains("status 0\n"), "records exit status: {text}");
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
        let on_success = format!("OnSuccess={unit}-record-ok.service");
        let on_failure = format!("OnFailure={unit}-record-fail.service");
        for property in [
            "TemporaryFileSystem=/:ro",
            "MountAPIVFS=yes",
            "BindLogSockets=no",
            on_success.as_str(),
            on_failure.as_str(),
            "BindReadOnlyPaths=/mirror/bin/job",
            "BindReadOnlyPaths=/mirror/input",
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
        assert!(
            !args
                .iter()
                .any(|a| a.starts_with("--property=ExecStopPost=")),
            "recorder must not run as ExecStopPost inside the job unit's mount view"
        );
        let view = UnitMountView::parse(&args);
        assert!(!view.exposes_host_path(Path::new("/journal")));
        assert!(!view.exposes_host_path(Path::new("/mirror/other")));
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
        assert_eq!(named[0], format!("{}.path", plan.unit));
        let timer = cutoff_timer(&plan, Path::new("/journal"), 1).join(" ");
        assert!(
            named[1].ends_with("-cutoff.timer") && timer.contains(&format!("{}-cutoff", plan.unit))
        );
        let rec_ok =
            recorder_service(&plan, Path::new("/journal"), RecorderTrigger::OnSuccess).join(" ");
        let rec_fail =
            recorder_service(&plan, Path::new("/journal"), RecorderTrigger::OnFailure).join(" ");
        assert_eq!(named[2], format!("{}-record-ok.path", plan.unit));
        assert_eq!(named[3], format!("{}-record-fail.path", plan.unit));
        assert_eq!(named[4], format!("{}.service", plan.unit));
        assert_eq!(named[5], format!("{}-record-ok.service", plan.unit));
        assert_eq!(named[6], format!("{}-record-fail.service", plan.unit));
        assert_eq!(named[7], format!("{}.slice", plan.unit));
        assert!(rec_ok.contains(&format!("--unit={}-record-ok", plan.unit)));
        assert!(rec_fail.contains(&format!("--unit={}-record-fail", plan.unit)));
        assert!(service.contains(&format!("--slice={}", named[7])));
        assert!(slice_call(&plan).contains(&named[7]));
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
            write_stand_in(&folder.path().join(name), script);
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
        let failed = match Linux::new().arm(&plan, journal.path()) {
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
        assert!(
            hidden.is_empty(),
            "plain unit builds from an empty root, not a deny list: {hidden:?}"
        );
        let view = UnitMountView::parse(&args);
        for unexposed in [
            "/root", "/srv", "/opt", "/mnt", "/media", "/var/lib", "/journal",
        ] {
            assert!(
                !view.exposes_host_path(Path::new(unexposed)),
                "plain unit must not expose {unexposed}"
            );
        }
    }

    #[test]
    fn a_unit_that_names_a_card_cannot_reach_the_hosts_socket_files() {
        let mut card = plan(2_000);
        card.request.bounds.device = Some("nvidia1".into());
        let args = held_service(&card, Path::new("/journal"));
        assert!(args.contains(&"--property=TemporaryFileSystem=/:ro".to_string()));
        assert!(args.contains(&"--property=BindLogSockets=no".to_string()));
        assert!(args.contains(&"--property=TemporaryFileSystem=/run:ro".to_string()));
        assert!(args.contains(&"--property=TemporaryFileSystem=/var/run:ro".to_string()));
        assert!(args.contains(
            &"--property=TemporaryFileSystem=/dev/shm:mode=1777,nosuid,nodev".to_string()
        ));
        assert!(args.contains(&"--property=InaccessiblePaths=-/dev/log".to_string()));
        let view = UnitMountView::parse(&args);
        for host_socket in [
            "/run/dbus/system_bus_socket",
            "/run/systemd/journal/socket",
            "/run/systemd/private",
            "/run/user/1000/bus",
            "/var/run/dbus/system_bus_socket",
            "/dev/log",
            "/run/udev/control",
            "/run/docker.sock",
            "/run/ssh-unix-local/socket",
            "/run/nvidia-persistenced/socket",
            "/etc/pacman.d/gnupg/S.gpg-agent",
            "/data/app/tmp/worker.sock",
            "/var/spool/postfix/public/pickup",
        ] {
            assert!(
                !view.exposes_host_path(Path::new(host_socket)),
                "card unit must not expose host socket {host_socket}"
            );
        }
        let plain = plan(2_000);
        let mut expected = walls_with_sockets(
            &plain,
            Path::new("/journal"),
            SocketWall::for_bounds(&plain.request.bounds),
        );
        let af = expected
            .iter()
            .position(|wall| wall == "RestrictAddressFamilies=")
            .unwrap();
        expected[af] = "RestrictAddressFamilies=AF_UNIX".to_string();
        assert_eq!(
            walls_with_sockets(
                &card,
                Path::new("/journal"),
                SocketWall::for_bounds(&card.request.bounds),
            ),
            expected
        );
    }

    /// The host's own `isolate` but for its account and its scratch, which a test cannot give
    /// away: the slice is made by the manager as it is for a job.
    struct Sliced;

    impl Backend for Sliced {
        fn isolate(&self, plan: &Plan) -> Result<(), Error> {
            slice(plan)
        }
        fn arm(&self, plan: &Plan, recorder: &Path) -> Result<(), Error> {
            Linux::new().arm(plan, recorder)
        }
        fn exec(&self, plan: &Plan) -> Result<(), Error> {
            Linux::new().exec(plan)
        }
        fn observe(&self, plan: &Plan) -> Result<Observation, Error> {
            Linux::new().observe(plan)
        }
        fn stop(&self, plan: &Plan) -> Result<(), Error> {
            Linux::new().stop(plan)
        }
        fn disarm(&self, plan: &Plan) -> Result<(), Error> {
            Linux::new().disarm(plan)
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

    /// Mount-namespace view read directly from `--property=...` arguments of `systemd-run`.
    struct UnitMountView {
        private_mounts: Vec<PathBuf>,
        private_mount_specs: Vec<String>,
        inaccessible: Vec<PathBuf>,
        rw_binds: Vec<PathBuf>,
        ro_binds: Vec<PathBuf>,
        binds: Vec<PathBuf>,
        mount_apivfs: bool,
        bind_log_sockets: Option<bool>,
        protect_proc_invisible: bool,
        private_devices: bool,
        protect_system: Option<String>,
        private_tmp: bool,
        protect_home_tmpfs: bool,
    }

    impl UnitMountView {
        fn parse(args: &[String]) -> Self {
            let mut private_mounts = Vec::new();
            let mut private_mount_specs = Vec::new();
            let mut inaccessible = Vec::new();
            let mut rw_binds = Vec::new();
            let mut ro_binds = Vec::new();
            let mut binds = Vec::new();
            let mut mount_apivfs = false;
            let mut bind_log_sockets = None;
            let mut protect_proc_invisible = false;
            let mut private_devices = false;
            let mut protect_system = None;
            let mut private_tmp = false;
            let mut protect_home_tmpfs = false;
            for arg in args {
                let Some(prop) = arg.strip_prefix("--property=") else {
                    continue;
                };
                if let Some(value) = prop.strip_prefix("TemporaryFileSystem=") {
                    for entry in value.split_whitespace() {
                        assert!(
                            !entry.starts_with('-'),
                            "TemporaryFileSystem must never ignore failures: {entry}"
                        );
                        private_mount_specs.push(entry.to_string());
                        let target = entry.split(':').next().unwrap();
                        private_mounts.push(PathBuf::from(target));
                    }
                } else if let Some(value) = prop.strip_prefix("InaccessiblePaths=") {
                    for entry in value.split_whitespace() {
                        let target = entry.strip_prefix('-').unwrap_or(entry);
                        inaccessible.push(PathBuf::from(target));
                    }
                } else if let Some(value) = prop.strip_prefix("BindPaths=") {
                    for entry in value.split_whitespace() {
                        assert!(
                            !entry.starts_with('-'),
                            "BindPaths must never ignore failures: {entry}"
                        );
                        let mut parts = entry.split(':');
                        let first = parts.next().unwrap();
                        let dest = PathBuf::from(parts.next().unwrap_or(first));
                        rw_binds.push(dest.clone());
                        binds.push(dest);
                    }
                } else if let Some(value) = prop.strip_prefix("BindReadOnlyPaths=") {
                    for entry in value.split_whitespace() {
                        assert!(
                            !entry.starts_with('-'),
                            "BindReadOnlyPaths must never ignore failures: {entry}"
                        );
                        let mut parts = entry.split(':');
                        let first = parts.next().unwrap();
                        let dest = PathBuf::from(parts.next().unwrap_or(first));
                        ro_binds.push(dest.clone());
                        binds.push(dest);
                    }
                } else if prop == "MountAPIVFS=yes" {
                    mount_apivfs = true;
                } else if prop == "BindLogSockets=no" {
                    bind_log_sockets = Some(false);
                } else if prop == "BindLogSockets=yes" {
                    bind_log_sockets = Some(true);
                } else if prop == "ProtectProc=invisible" {
                    protect_proc_invisible = true;
                } else if prop == "PrivateDevices=yes" {
                    private_devices = true;
                } else if let Some(value) = prop.strip_prefix("ProtectSystem=") {
                    protect_system = Some(value.to_string());
                } else if prop == "PrivateTmp=yes" {
                    private_tmp = true;
                } else if prop == "ProtectHome=tmpfs" {
                    protect_home_tmpfs = true;
                }
            }
            Self {
                private_mounts,
                private_mount_specs,
                inaccessible,
                rw_binds,
                ro_binds,
                binds,
                mount_apivfs,
                bind_log_sockets,
                protect_proc_invisible,
                private_devices,
                protect_system,
                private_tmp,
                protect_home_tmpfs,
            }
        }

        fn private_roots(&self) -> Vec<PathBuf> {
            // In systemd's `setup_namespace()`, `ProtectSystem=strict` puts `READONLY` (mode 13)
            // on `/`, which sorts ahead of `TMPFS` (mode 17) and causes `drop_duplicates()` to
            // drop `TemporaryFileSystem=/:ro`.
            let root_dropped = self.protect_system.as_deref() == Some("strict");
            let mut roots: Vec<PathBuf> = self
                .private_mounts
                .iter()
                .filter(|p| !(root_dropped && p.as_path() == Path::new("/")))
                .cloned()
                .collect();
            if self.private_devices {
                roots.push(PathBuf::from("/dev"));
            }
            if self.private_tmp {
                roots.push(PathBuf::from("/tmp"));
                roots.push(PathBuf::from("/var/tmp"));
            }
            if self.protect_home_tmpfs {
                roots.push(PathBuf::from("/home"));
                roots.push(PathBuf::from("/root"));
                roots.push(PathBuf::from("/run/user"));
            }
            roots
        }

        fn effective_binds(&self) -> Vec<PathBuf> {
            let mut effective = self.binds.clone();
            if self.mount_apivfs && !self.private_devices {
                effective.push(PathBuf::from("/dev"));
            }
            effective
        }

        fn leaks_journal_sockets(&self, host_path: &Path) -> bool {
            self.mount_apivfs
                && self.bind_log_sockets != Some(false)
                && host_path.starts_with("/run/systemd/journal")
        }

        /// Whether `host_path` from the host filesystem is visible inside this unit's mount view.
        fn exposes_host_path(&self, host_path: &Path) -> bool {
            if self.leaks_journal_sockets(host_path) {
                return true;
            }
            let depth = |p: &Path| p.components().count();
            let deepest_hide = self
                .private_roots()
                .into_iter()
                .chain(self.inaccessible.iter().cloned())
                .filter(|root| host_path.starts_with(root))
                .map(|root| depth(&root))
                .max();
            let Some(hidden_depth) = deepest_hide else {
                return true;
            };
            self.effective_binds()
                .iter()
                .filter(|bind| host_path.starts_with(bind))
                .map(|bind| depth(bind))
                .max()
                .is_some_and(|bind_depth| bind_depth > hidden_depth)
        }

        /// Whether a path created later by the host under `host_path` is isolated by a private
        /// mount (not merely by an `InaccessiblePaths=-...` entry that `-` would skip if absent).
        fn hidden_by_private_mount_alone(&self, host_path: &Path) -> bool {
            if self.leaks_journal_sockets(host_path) {
                return false;
            }
            let depth = |p: &Path| p.components().count();
            let Some(private_depth) = self
                .private_roots()
                .into_iter()
                .filter(|root| host_path.starts_with(root))
                .map(|root| depth(&root))
                .max()
            else {
                return false;
            };
            !self
                .effective_binds()
                .iter()
                .filter(|bind| host_path.starts_with(bind))
                .map(|bind| depth(bind))
                .max()
                .is_some_and(|bind_depth| bind_depth > private_depth)
        }
    }

    #[test]
    fn a_card_unit_sees_no_host_socket_file_under_any_name_it_was_not_given() {
        let mut card = plan(2_000);
        card.request.bounds.device = Some("nvidia1".into());
        let plain = plan(2_000);

        let args = held_service(&card, Path::new("/journal"));
        assert!(args.contains(&"--property=TemporaryFileSystem=/:ro".to_string()));
        assert!(args.contains(&"--property=MountAPIVFS=yes".to_string()));
        assert!(args.contains(&"--property=BindLogSockets=no".to_string()));
        assert!(args.contains(&"--property=TemporaryFileSystem=/run:ro".to_string()));
        assert!(args.contains(&"--property=TemporaryFileSystem=/var/run:ro".to_string()));
        assert!(args.contains(
            &"--property=TemporaryFileSystem=/dev/shm:mode=1777,nosuid,nodev".to_string()
        ));

        let view = UnitMountView::parse(&args);
        assert!(
            !view
                .binds
                .iter()
                .any(|p| p.starts_with("/run") || p.starts_with("/var/run")),
            "nothing under /run or /var/run is given back: {:?}",
            view.binds
        );

        for host_socket in [
            "/run/a-new-daemon/sock",
            "/run/ssh-unix-local/socket",
            "/run/nvidia-persistenced/socket",
            "/run/dbus/system_bus_socket",
            "/run/systemd/journal/socket",
            "/run/user/1000/bus",
            "/var/run/a-new-daemon/sock",
            "/var/run/ssh-unix-local/socket",
            "/tmp/host-agent.sock",
            "/var/tmp/host-daemon.sock",
            "/dev/shm/host-ipc.sock",
            "/dev/log",
            "/var/lib/some-daemon/control.sock",
            "/var/spool/postfix/public/pickup",
            "/root/.ssh/agent.sock",
            "/srv/app/sock",
            "/opt/tool/sock",
            "/mnt/share/sock",
            "/media/usb/sock",
            "/journal/oneiron.sock",
            "/data/app/tmp/worker.sock",
            "/etc/pacman.d/gnupg/S.gpg-agent",
            "/a-random-root-folder/listen.sock",
        ] {
            assert!(
                !view.exposes_host_path(Path::new(host_socket)),
                "card unit must not see host socket {host_socket}"
            );
        }
        let home_socket = Path::new("/home").join("user").join(".gnupg/S.gpg-agent");
        assert!(
            !view.exposes_host_path(&home_socket),
            "card unit must not see host socket {}",
            home_socket.display()
        );

        // What was explicitly allowed stays visible.
        assert!(view.exposes_host_path(Path::new("/mirror/bin/job")));
        assert!(view.exposes_host_path(Path::new("/mirror/input")));
        assert!(view.exposes_host_path(Path::new("/scratch/out")));
        assert!(!view.exposes_host_path(Path::new("/mirror/other")));

        // A plain unit shares the same empty-root allow-list view (including empty private /run,
        // /var/run, /dev/shm:ro), with empty AF list and PrivateDevices=yes.
        let plain_args = held_service(&plain, Path::new("/journal"));
        assert!(plain_args.contains(&"--property=TemporaryFileSystem=/:ro".to_string()));
        assert!(plain_args.contains(&"--property=TemporaryFileSystem=/run:ro".to_string()));
        assert!(plain_args.contains(&"--property=TemporaryFileSystem=/var/run:ro".to_string()));
        assert!(plain_args.contains(&"--property=TemporaryFileSystem=/dev/shm:ro".to_string()));
        assert!(plain_args.contains(&"--property=RestrictAddressFamilies=".to_string()));
        assert!(plain_args.contains(&"--property=PrivateDevices=yes".to_string()));
    }

    #[test]
    fn a_socket_file_the_host_makes_later_under_run_is_not_seen_by_a_card_unit() {
        let mut card = plan(2_000);
        card.request.bounds.device = Some("nvidia0".into());

        let args = held_service(&card, Path::new("/journal"));
        let view = UnitMountView::parse(&args);
        assert!(
            !view
                .inaccessible
                .iter()
                .any(|p| p.starts_with("/run") || p.starts_with("/var/run")),
            "card view must not rely on InaccessiblePaths under /run: {:?}",
            view.inaccessible
        );

        for created_later in [
            "/run/created-after-start.sock",
            "/run/future-daemon/nested/socket",
            "/run/.hidden-daemon/sock",
            "/run/docker.sock",
            "/run/user/1000/late.sock",
            "/var/run/created-after-start/sock",
            "/tmp/late-host.sock",
            "/var/tmp/late-host.sock",
            "/dev/shm/late-host.sock",
            "/created-later-under-root/listen.sock",
            "/etc/late-daemon.sock",
        ] {
            assert!(
                view.hidden_by_private_mount_alone(Path::new(created_later)),
                "host path created later must be hidden by private mount alone: {created_later}"
            );
        }
        let late_home = Path::new("/home").join("user").join("late.sock");
        assert!(
            view.hidden_by_private_mount_alone(&late_home),
            "host path created later must be hidden by private mount alone: {}",
            late_home.display()
        );
    }

    #[test]
    fn a_card_unit_does_not_start_when_the_manager_refuses_its_private_run_mount() {
        let programs = programs(REFUSED);
        let place = tempfile::tempdir().unwrap();
        let mut request = plan(2_000).request;
        request.bounds.device = Some("nvidia1".into());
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
        assert!(
            failed
                .command
                .contains("--property=TemporaryFileSystem=/run:ro"),
            "{}",
            failed.command
        );
        assert!(
            failed
                .command
                .contains("--property=TemporaryFileSystem=/var/run:ro"),
            "{}",
            failed.command
        );
        assert!(
            failed
                .command
                .contains("--property=RestrictAddressFamilies=AF_UNIX"),
            "{}",
            failed.command
        );
        let log = fs::read_to_string(programs.path().join("log")).unwrap();
        let systemd_run_lines: Vec<_> = log
            .lines()
            .filter(|line| line.starts_with("systemd-run "))
            .collect();
        assert_eq!(
            systemd_run_lines.len(),
            1,
            "must never retry with weaker walls or list alone: {log}"
        );
        assert!(
            systemd_run_lines[0].contains("--property=TemporaryFileSystem=/run:ro")
                && systemd_run_lines[0].contains("--property=TemporaryFileSystem=/var/run:ro")
                && systemd_run_lines[0]
                    .contains("--property=TemporaryFileSystem=/dev/shm:mode=1777,nosuid,nodev"),
            "systemd-run call must include every private mount wall: {}",
            systemd_run_lines[0]
        );
        assert!(
            !log.lines().any(|line| line.starts_with("systemctl start ")),
            "refused card unit must never start: {log}"
        );
        let slice = format!("oneiron-job-{}.slice", request.key.to_hex());
        assert!(
            log.contains(&format!("\nstopped {slice}\n")),
            "disarm must stop the slice: {log}"
        );
        let end = control.end(request.key).unwrap().unwrap();
        assert_eq!(end.cause, Cause::Failed);
    }

    #[test]
    fn the_card_proof_walks_the_units_view_and_lists_every_socket_it_can_reach() {
        let script_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../hosts/home/tests/train_order_on_a_card.sh");
        let script = fs::read_to_string(&script_path)
            .unwrap_or_else(|e| panic!("read {}: {e}", script_path.display()));

        // Shell syntax check of the whole card proof script.
        let bash_check = command_output("bash", &["-n", script_path.to_str().unwrap()]);
        assert!(
            bash_check.status.success(),
            "bash -n failed: {}",
            String::from_utf8_lossy(&bash_check.stderr)
        );

        // Extract the embedded prove.py and talk.py scripts verbatim.
        let extract = |marker: &str| -> String {
            let start = script
                .find(marker)
                .unwrap_or_else(|| panic!("missing {marker}"));
            let body = &script[start + marker.len()..];
            let end = body.find("\nPY\n").expect("missing closing PY heredoc");
            body[..end].to_string()
        };
        let prove_py = extract("cat > \"$T/prove.py\" <<'PY'\n");
        let talk_py = extract("cat > \"$T/talk.py\" <<'PY'\n");

        // prove.py walks mountinfo mounts for sockets and tries AF_UNIX connect().
        assert!(prove_py.contains("/proc/self/mountinfo"), "walks mounts");
        assert!(prove_py.contains("S_ISSOCK"), "finds socket files");
        assert!(prove_py.contains("AF_UNIX"), "probes AF_UNIX");
        assert!(prove_py.contains(".connect("), "tries connect() on sockets");
        // talk.py enables the socket walk on the card unit and fails if any host socket answers.
        assert!(
            talk_py.contains("\"walk_sockets\": True"),
            "card order must walk sockets"
        );
        assert!(
            talk_py.contains("sockets.get(\"reachable\")") && talk_py.contains("failed.append("),
            "card proof must fail when any host socket answers"
        );

        // Run the script's real audit_sockets() against live AF_UNIX stream/dgram sockets,
        // a symlink to a live socket, a dead socket, and an empty directory.
        let tmp = tempfile::tempdir().unwrap();
        let prove_file = tmp.path().join("prove.py");
        fs::write(&prove_file, &prove_py).unwrap();
        let talk_file = tmp.path().join("talk.py");
        fs::write(&talk_file, &talk_py).unwrap();

        let py_check = r#"
import importlib.util, json, os, py_compile, socket, sys

prove_file, talk_file, work = sys.argv[1:]
py_compile.compile(prove_file, doraise=True)
py_compile.compile(talk_file, doraise=True)

spec = importlib.util.spec_from_file_location("prove", prove_file)
prove = importlib.util.module_from_spec(spec)
spec.loader.exec_module(prove)

live_dir = os.path.join(work, "live")
os.makedirs(os.path.join(live_dir, "a-new-daemon"))
empty_dir = os.path.join(work, "empty")
os.makedirs(empty_dir)

stream_path = os.path.join(live_dir, "a-new-daemon", "sock")
dgram_path = os.path.join(live_dir, "dgram.sock")
dead_path = os.path.join(live_dir, "dead.sock")
link_path = os.path.join(live_dir, "link-to-sock")

s_stream = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s_stream.bind(stream_path)
s_stream.listen(4)

s_dgram = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
s_dgram.bind(dgram_path)

s_dead = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s_dead.bind(dead_path)
s_dead.close()

os.symlink(stream_path, link_path)

try:
    live_report = prove.audit_sockets([live_dir])
    empty_report = prove.audit_sockets([empty_dir])
finally:
    s_stream.close()
    s_dgram.close()

seen_paths = {item["path"] for item in live_report["seen"]}
reach_paths = {item["path"] for item in live_report["reachable"]}
assert {stream_path, dgram_path, dead_path, link_path} <= seen_paths, seen_paths
assert {stream_path, dgram_path, link_path} <= reach_paths, reach_paths
assert dead_path not in reach_paths, reach_paths
assert empty_report["seen"] == [], empty_report
assert empty_report["reachable"] == [], empty_report
print("ok")
"#;
        let out = command_output(
            "python3",
            &[
                "-I",
                "-B",
                "-c",
                py_check,
                prove_file.to_str().unwrap(),
                talk_file.to_str().unwrap(),
                tmp.path().to_str().unwrap(),
            ],
        );
        assert!(
            out.status.success(),
            "python check failed: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn make_private_scratch(path: &Path) -> PathBuf {
        fs::create_dir_all(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        path.to_path_buf()
    }

    fn cuda_cache_envs(args: &[String]) -> Vec<PathBuf> {
        args.iter()
            .filter_map(|arg| {
                arg.strip_prefix("--property=Environment=")
                    .and_then(|env| env.strip_prefix(&format!("{KERNEL_CACHE_ENV}=")))
                    .map(PathBuf::from)
            })
            .collect()
    }

    fn assert_no_cuda_cache_env(args: &[String]) {
        assert!(
            cuda_cache_envs(args).is_empty(),
            "unexpected {KERNEL_CACHE_ENV} property: {args:?}"
        );
        assert!(
            !args.iter().any(|arg| arg.contains(KERNEL_CACHE_ENV)),
            "unexpected mention of {KERNEL_CACHE_ENV}: {args:?}"
        );
    }

    struct ClearStandIns;

    impl ClearStandIns {
        fn new() -> Self {
            STAND_INS.set(None);
            Self
        }
    }

    impl Drop for ClearStandIns {
        fn drop(&mut self) {
            STAND_INS.set(None);
        }
    }

    #[test]
    fn a_card_unit_keeps_its_compiled_kernels_in_its_orders_scratch() {
        let place = tempfile::tempdir().unwrap();
        let scratch = make_private_scratch(&place.path().join("order-scratch"));
        let uid = own_uid().unwrap();

        let mut card = plan(2_000);
        card.request.bounds.device = Some("nvidia0".into());
        card.request.scratch = scratch.clone();

        let cache = KernelCache::prepare(&card.request, uid, false);
        let expected_cache = scratch.join(KERNEL_CACHE_DIR);
        assert_eq!(cache, KernelCache::InScratch(expected_cache.clone()));

        let meta = fs::symlink_metadata(&expected_cache).unwrap();
        assert!(meta.is_dir(), "cache must be a real directory");
        assert_eq!(meta.uid(), uid, "cache must belong to the unit's user");
        assert_eq!(meta.mode() & 0o7777, 0o700, "cache must have mode 0700");

        let sockets = SocketWall::for_bounds(&card.request.bounds);
        let args = held_service_with(&card, Path::new("/journal"), sockets, &cache);
        let env_prop = format!(
            "--property=Environment={KERNEL_CACHE_ENV}={}",
            expected_cache.display()
        );
        assert_eq!(cuda_cache_envs(&args), vec![expected_cache.clone()]);
        assert!(args.contains(&env_prop), "{args:?}");
        assert!(expected_cache.starts_with(&scratch));
        assert_eq!(expected_cache.parent(), Some(scratch.as_path()));
        assert_eq!(
            fs::canonicalize(&expected_cache).unwrap(),
            fs::canonicalize(&scratch).unwrap().join(KERNEL_CACHE_DIR)
        );

        // Card socket walls stay untouched and no extra writable bind is added.
        let view = UnitMountView::parse(&args);
        assert!(view.exposes_host_path(&expected_cache));
        assert!(!view.exposes_host_path(Path::new("/run/a-new-daemon/sock")));
        assert_eq!(
            view.rw_binds,
            vec![scratch.clone()],
            "scratch must remain the one writable order bind"
        );
        let mut expected_ro: Vec<PathBuf> = base_paths().collect();
        expected_ro.push(PathBuf::from("/mirror/bin/job"));
        expected_ro.push(PathBuf::from("/mirror/input"));
        assert_eq!(view.ro_binds, expected_ro);
        let without_cache: Vec<String> = args
            .iter()
            .filter(|arg| *arg != &env_prop)
            .cloned()
            .collect();
        let baseline = held_service_with(&card, Path::new("/journal"), sockets, &KernelCache::None);
        assert_eq!(without_cache, baseline);

        // A warm cache already prepared inside this order's scratch stays intact on reuse.
        let compiled = expected_cache.join("kernel.cubin");
        fs::write(&compiled, b"compiled").unwrap();
        assert_eq!(
            KernelCache::prepare(&card.request, uid, false),
            KernelCache::InScratch(expected_cache)
        );
        assert_eq!(fs::read(&compiled).unwrap(), b"compiled");
    }

    #[test]
    fn no_two_orders_share_a_kernel_cache() {
        let place = tempfile::tempdir().unwrap();
        let scratch_a = make_private_scratch(&place.path().join("order-a"));
        let scratch_b = make_private_scratch(&place.path().join("order-b"));
        let uid = own_uid().unwrap();

        let make_card = |label: &[u8], scratch: PathBuf| {
            let mut p = plan(2_000);
            p.request.key = Id::of(Purpose::new("test.host.job.unit.order"), &[label]);
            p.unit = format!("oneiron-job-{}", p.request.key.to_hex());
            p.request.bounds.device = Some("nvidia0".into());
            p.request.scratch = scratch;
            p
        };
        let order_a = make_card(b"order-a", scratch_a.clone());
        let order_b = make_card(b"order-b", scratch_b.clone());

        let cache_a = KernelCache::prepare(&order_a.request, uid, false);
        let cache_b = KernelCache::prepare(&order_b.request, uid, false);
        let args_a = held_service_with(
            &order_a,
            Path::new("/journal"),
            SocketWall::for_bounds(&order_a.request.bounds),
            &cache_a,
        );
        let args_b = held_service_with(
            &order_b,
            Path::new("/journal"),
            SocketWall::for_bounds(&order_b.request.bounds),
            &cache_b,
        );

        let envs_a = cuda_cache_envs(&args_a);
        let envs_b = cuda_cache_envs(&args_b);
        assert_eq!(envs_a.len(), 1);
        assert_eq!(envs_b.len(), 1);
        let (path_a, path_b) = (&envs_a[0], &envs_b[0]);

        assert_ne!(path_a, path_b);
        assert!(path_a.starts_with(&scratch_a) && !path_a.starts_with(&scratch_b));
        assert!(path_b.starts_with(&scratch_b) && !path_b.starts_with(&scratch_a));
        assert_ne!(
            fs::canonicalize(path_a).unwrap(),
            fs::canonicalize(path_b).unwrap()
        );
        let meta_a = fs::symlink_metadata(path_a).unwrap();
        let meta_b = fs::symlink_metadata(path_b).unwrap();
        assert_ne!((meta_a.dev(), meta_a.ino()), (meta_b.dev(), meta_b.ino()));

        let view_a = UnitMountView::parse(&args_a);
        let view_b = UnitMountView::parse(&args_b);
        assert!(view_a.binds.contains(&scratch_a) && !view_a.binds.contains(&scratch_b));
        assert!(view_b.binds.contains(&scratch_b) && !view_b.binds.contains(&scratch_a));
        assert!(
            !args_a
                .iter()
                .any(|arg| arg.contains(&scratch_b.display().to_string()))
        );
        assert!(
            !args_b
                .iter()
                .any(|arg| arg.contains(&scratch_a.display().to_string()))
        );
    }

    #[test]
    fn a_unit_that_names_no_card_gets_no_kernel_cache() {
        let _clear = ClearStandIns::new();
        let place = tempfile::tempdir().unwrap();
        let scratch = make_private_scratch(&place.path().join("cpu-scratch"));
        let uid = own_uid().unwrap();

        let mut plain = plan(2_000);
        plain.request.bounds.device = None;
        plain.request.scratch = scratch.clone();

        let cache = KernelCache::prepare(&plain.request, uid, false);
        assert_eq!(cache, KernelCache::None);
        assert!(
            !scratch.join(KERNEL_CACHE_DIR).exists(),
            "no-card unit must not create cuda-cache"
        );
        let sockets = SocketWall::for_bounds(&plain.request.bounds);
        let args = held_service_with(&plain, Path::new("/journal"), sockets, &cache);
        assert_no_cuda_cache_env(&args);
        assert_no_cuda_cache_env(&held_service(&plain, Path::new("/journal")));

        // Even if a mode-0700 cuda-cache folder is present in scratch, a no-card unit never gets it.
        let manual = scratch.join(KERNEL_CACHE_DIR);
        fs::create_dir(&manual).unwrap();
        fs::set_permissions(&manual, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            KernelCache::prepare(&plain.request, uid, false),
            KernelCache::None
        );
        assert_eq!(
            KernelCache::verified(&plain.request, uid),
            KernelCache::None
        );
        let args_with_dir = held_service_with(
            &plain,
            Path::new("/journal"),
            sockets,
            &KernelCache::verified(&plain.request, uid),
        );
        assert_no_cuda_cache_env(&args_with_dir);
    }

    #[test]
    fn a_kernel_cache_folder_the_unit_did_not_get_from_the_host_is_not_used() {
        use std::os::unix::fs::symlink;

        let _clear = ClearStandIns::new();
        let place = tempfile::tempdir().unwrap();
        let uid = own_uid().unwrap();
        let foreign_uid = if uid == 65_534 { 1 } else { 65_534 };

        let card_with_scratch = |scratch: PathBuf| {
            let mut p = plan(2_000);
            p.request.bounds.device = Some("nvidia1".into());
            p.request.scratch = scratch;
            p
        };

        // 1. Missing folder: verified returns None and held_service emits no variable.
        let missing = make_private_scratch(&place.path().join("missing"));
        let card = card_with_scratch(missing);
        let cache = KernelCache::verified(&card.request, uid);
        assert_eq!(cache, KernelCache::None);
        let args = held_service_with(
            &card,
            Path::new("/journal"),
            SocketWall::for_bounds(&card.request.bounds),
            &cache,
        );
        assert_no_cuda_cache_env(&args);

        // 2. Host cannot make folder (read-only scratch): prepare returns None cleanly.
        let ro_scratch = make_private_scratch(&place.path().join("ro-scratch"));
        fs::set_permissions(&ro_scratch, fs::Permissions::from_mode(0o500)).unwrap();
        let ro_card = card_with_scratch(ro_scratch.clone());
        let ro_cache = KernelCache::prepare(&ro_card.request, uid, false);
        fs::set_permissions(&ro_scratch, fs::Permissions::from_mode(0o700)).unwrap();
        if uid != 0 {
            assert_eq!(ro_cache, KernelCache::None);
            assert!(!ro_scratch.join(KERNEL_CACHE_DIR).exists());
        }

        // 3. Host cannot chown folder to unit's uid when unprivileged: cleans up and returns None.
        if uid != 0 {
            let unchownable = make_private_scratch(&place.path().join("unchownable"));
            let card = card_with_scratch(unchownable.clone());
            assert_eq!(
                KernelCache::prepare(&card.request, foreign_uid, true),
                KernelCache::None
            );
            assert!(
                !unchownable.join(KERNEL_CACHE_DIR).exists(),
                "failed prepare must not leave an un-chowned cache directory behind"
            );
        }

        // 4. Foreign owner: folder owned by another uid is rejected, including via `held_service`.
        let foreign = make_private_scratch(&place.path().join("foreign-owner"));
        let foreign_cache = foreign.join(KERNEL_CACHE_DIR);
        fs::create_dir(&foreign_cache).unwrap();
        fs::set_permissions(&foreign_cache, fs::Permissions::from_mode(0o700)).unwrap();
        let mut foreign_card = card_with_scratch(foreign);
        assert_eq!(
            KernelCache::verified(&foreign_card.request, foreign_uid),
            KernelCache::None
        );
        assert_eq!(
            KernelCache::verified_with_scratch_uid(&foreign_card.request, uid, foreign_uid),
            KernelCache::None
        );
        assert_eq!(
            KernelCache::prepare(&foreign_card.request, foreign_uid, false),
            KernelCache::None
        );
        if uid != 65_534 {
            foreign_card.request.account = "nobody".into();
            assert_no_cuda_cache_env(&held_service(&foreign_card, Path::new("/journal")));
        }

        // 5. Symlink escape to an outside folder: never followed, never used, outside never named.
        let outside = make_private_scratch(&place.path().join("outside-shared-cache"));
        let symlink_scratch = make_private_scratch(&place.path().join("symlink-cache"));
        symlink(&outside, symlink_scratch.join(KERNEL_CACHE_DIR)).unwrap();
        let sym_card = card_with_scratch(symlink_scratch);
        assert_eq!(
            KernelCache::prepare(&sym_card.request, uid, false),
            KernelCache::None
        );
        assert_eq!(
            KernelCache::verified(&sym_card.request, uid),
            KernelCache::None
        );
        let sym_args = held_service_with(
            &sym_card,
            Path::new("/journal"),
            SocketWall::for_bounds(&sym_card.request.bounds),
            &KernelCache::verified(&sym_card.request, uid),
        );
        assert_no_cuda_cache_env(&sym_args);
        assert!(
            !sym_args
                .iter()
                .any(|arg| arg.contains(&outside.display().to_string()))
        );

        // 6. Symlinked scratch itself: rejected even when the target has a valid cuda-cache.
        let real_scratch = make_private_scratch(&place.path().join("real-scratch"));
        let real_cache = real_scratch.join(KERNEL_CACHE_DIR);
        fs::create_dir(&real_cache).unwrap();
        fs::set_permissions(&real_cache, fs::Permissions::from_mode(0o700)).unwrap();
        let alias = place.path().join("scratch-alias");
        symlink(&real_scratch, &alias).unwrap();
        let alias_card = card_with_scratch(alias);
        assert_eq!(
            KernelCache::prepare(&alias_card.request, uid, false),
            KernelCache::None
        );
        assert_eq!(
            KernelCache::verified(&alias_card.request, uid),
            KernelCache::None
        );

        // 7. Regular file at `<scratch>/cuda-cache`: rejected.
        let file_scratch = make_private_scratch(&place.path().join("file-at-cache"));
        fs::write(file_scratch.join(KERNEL_CACHE_DIR), b"not-a-dir").unwrap();
        let file_card = card_with_scratch(file_scratch);
        assert_eq!(
            KernelCache::prepare(&file_card.request, uid, false),
            KernelCache::None
        );
        assert_eq!(
            KernelCache::verified(&file_card.request, uid),
            KernelCache::None
        );

        // 8. Wrong permissions (group/other accessible or not 0700): rejected and not adopted.
        for bad_mode in [0o755, 0o770, 0o777, 0o500] {
            let mode_scratch =
                make_private_scratch(&place.path().join(format!("bad-mode-{bad_mode:o}")));
            let cache_dir = mode_scratch.join(KERNEL_CACHE_DIR);
            fs::create_dir(&cache_dir).unwrap();
            fs::set_permissions(&cache_dir, fs::Permissions::from_mode(bad_mode)).unwrap();
            let card = card_with_scratch(mode_scratch);
            assert_eq!(
                KernelCache::prepare(&card.request, uid, false),
                KernelCache::None,
                "mode {bad_mode:o} must not be accepted"
            );
            assert_eq!(
                KernelCache::verified(&card.request, uid),
                KernelCache::None,
                "mode {bad_mode:o} must fail verification"
            );
            assert_eq!(
                fs::symlink_metadata(&cache_dir).unwrap().mode() & 0o7777,
                bad_mode,
                "prepare must not silently chmod an existing bad-mode directory"
            );
            fs::set_permissions(&cache_dir, fs::Permissions::from_mode(0o700)).unwrap();
        }

        // 9. Non-plain or unsafe scratch paths, and declared-output collision: rejected.
        for bad_scratch in [
            place.path().join("a/../b"),
            PathBuf::from("relative/scratch"),
            place.path().join("has space"),
            place.path().join("has:colon"),
        ] {
            let card = card_with_scratch(bad_scratch);
            assert_eq!(
                KernelCache::prepare(&card.request, uid, false),
                KernelCache::None
            );
            assert_eq!(KernelCache::verified(&card.request, uid), KernelCache::None);
        }
        let output_collision = make_private_scratch(&place.path().join("output-collision"));
        let mut out_card = card_with_scratch(output_collision.clone());
        out_card.request.outputs = vec![PathBuf::from(KERNEL_CACHE_DIR)];
        assert_eq!(
            KernelCache::prepare(&out_card.request, uid, false),
            KernelCache::None
        );
        assert!(!output_collision.join(KERNEL_CACHE_DIR).exists());

        // 10. End-to-end `Linux::arm` succeeds without `CUDA_CACHE_PATH` when cache is missing or
        //     foreign-owned, keeping every card socket wall intact.
        let stand_ins = tempfile::tempdir().unwrap();
        for (name, body) in [
            ("busctl", ""),
            ("systemd-run", ""),
            ("systemctl", SYSTEMCTL),
            (
                "getent",
                "echo 'nobody:x:65534:65534:nobody:/:/usr/bin/nologin'",
            ),
        ] {
            write_stand_in(&stand_ins.path().join(name), body);
        }
        STAND_INS.set(Some(stand_ins.path().to_path_buf()));

        let journal = tempfile::tempdir().unwrap();
        let arm_scratch = make_private_scratch(&place.path().join("arm-foreign-scratch"));
        let arm_cache = arm_scratch.join(KERNEL_CACHE_DIR);
        fs::create_dir(&arm_cache).unwrap();
        fs::set_permissions(&arm_cache, fs::Permissions::from_mode(0o700)).unwrap();

        let now = Moment(now_ms().unwrap());
        let mut req = plan(2_000).request;
        req.account = "nobody".into();
        req.bounds.device = Some("nvidia0".into());
        req.bounds.maximum_ms = 60_000;
        req.scratch = arm_scratch;
        let live_card = crate::bind(req, now).unwrap();

        Linux::new()
            .arm(&live_card, journal.path())
            .expect("missing/foreign kernel cache must not block card unit start");
        let log = fs::read_to_string(stand_ins.path().join("log")).unwrap();
        let service_line = log
            .lines()
            .find(|line| line.starts_with(&format!("systemd-run --unit={} ", live_card.unit)))
            .expect("systemd-run armed the card service");
        assert!(
            !service_line.contains(KERNEL_CACHE_ENV),
            "foreign kernel cache must not set {KERNEL_CACHE_ENV}: {service_line}"
        );
        assert!(
            service_line.contains("--property=TemporaryFileSystem=/run:ro")
                && service_line.contains("--property=TemporaryFileSystem=/var/run:ro")
                && service_line
                    .contains("--property=TemporaryFileSystem=/dev/shm:mode=1777,nosuid,nodev")
                && service_line.contains("--property=RestrictAddressFamilies=AF_UNIX"),
            "card socket walls must stay intact: {service_line}"
        );
    }

    #[test]
    fn a_job_units_view_is_built_from_nothing_and_holds_only_named_entries() {
        let plain = plan(2_000);
        let mut card = plan(2_000);
        card.request.bounds.device = Some("nvidia1".into());

        for (label, current, is_card) in [("plain", &plain, false), ("card", &card, true)] {
            let args = held_service(current, Path::new("/journal"));
            let view = UnitMountView::parse(&args);

            // Starts from an empty read-only root tmpfs, never a deny-list over the host's root.
            assert!(
                view.private_mount_specs.contains(&"/:ro".to_string()),
                "{label}: must mount empty read-only root"
            );
            assert_eq!(
                view.protect_system, None,
                "{label}: ProtectSystem=strict would drop TemporaryFileSystem=/:ro in systemd"
            );
            assert!(
                !view.protect_home_tmpfs,
                "{label}: no ProtectHome deny-list"
            );
            assert!(!view.private_tmp, "{label}: no PrivateTmp deny-list");
            assert!(
                view.mount_apivfs,
                "{label}: kernel views mounted by manager"
            );
            assert_eq!(
                view.bind_log_sockets,
                Some(false),
                "{label}: host journal sockets must not be bound into /run"
            );
            assert!(view.protect_proc_invisible, "{label}: ProtectProc stays");

            // Every writable bind is the order's scratch alone.
            assert_eq!(
                view.rw_binds,
                vec![PathBuf::from("/scratch")],
                "{label}: only scratch is writable"
            );

            // Every read-only bind is either a machine base entry or an order entry/input.
            let mut expected_ro: Vec<PathBuf> = base_paths().collect();
            expected_ro.push(PathBuf::from("/mirror/bin/job"));
            expected_ro.push(PathBuf::from("/mirror/input"));
            assert_eq!(
                view.ro_binds, expected_ro,
                "{label}: read-only binds must be machine base + order entry/inputs alone"
            );

            // Every private mount is the empty root or the device's empty /run, /var/run, /dev/shm.
            let expected_shm = if is_card {
                CARD_SHM_MOUNT
            } else {
                PLAIN_SHM_MOUNT
            };
            assert_eq!(
                view.private_mount_specs,
                vec![
                    EMPTY_ROOT.to_string(),
                    "/run:ro".to_string(),
                    "/var/run:ro".to_string(),
                    expected_shm.to_string(),
                ],
                "{label}: private mounts must be root + /run + /var/run + /dev/shm only"
            );

            // Named base and order entries are exposed; every unnamed host path is hidden.
            for entry in MACHINE_BASE {
                assert!(
                    view.exposes_host_path(Path::new(entry.path)),
                    "{label}: base entry {} must be visible",
                    entry.path
                );
            }
            assert!(view.exposes_host_path(Path::new("/mirror/bin/job")));
            assert!(view.exposes_host_path(Path::new("/mirror/input")));
            assert!(view.exposes_host_path(Path::new("/scratch/out")));

            for unnamed in [
                "/data/app/tmp/sock",
                "/data/other/tmp/sock",
                "/.snapshots/1/snapshot",
                "/boot/vmlinuz-linux",
                "/var/log/journal",
                "/var/cache/pacman/pkg/a.pkg",
                "/var/lib/systemd/random-seed",
                "/var/spool/postfix/public/pickup",
                "/etc/shadow",
                "/etc/passwd",
                "/etc/pacman.d/gnupg/S.gpg-agent",
                "/etc/ssh/ssh_host_ed25519_key",
                "/root/.ssh/id_ed25519",
                "/opt/secret/file",
                "/srv/app/db",
                "/mnt/nas/file",
                "/media/usb/file",
                "/tmp/host-file",
                "/var/tmp/host-file",
                "/run/dbus/system_bus_socket",
                "/run/systemd/journal/socket",
                "/var/run/dbus/system_bus_socket",
                "/dev/shm/host-shm",
                "/journal/claim",
                "/mirror/unpinned",
                "/random-planted-folder/file",
            ] {
                assert!(
                    !view.exposes_host_path(Path::new(unnamed)),
                    "{label}: unnamed host path {unnamed} must not be visible"
                );
            }
            for (parent, child) in [("home", "someone/secret"), ("Users", "account/file")] {
                let unnamed = Path::new("/").join(parent).join(child);
                assert!(
                    !view.exposes_host_path(&unnamed),
                    "{label}: unnamed host path {} must not be visible",
                    unnamed.display()
                );
            }

            if is_card {
                assert!(view.exposes_host_path(Path::new("/dev/nvidia1")));
                assert!(!view.exposes_host_path(Path::new("/dev/log")));
            } else {
                assert!(!view.exposes_host_path(Path::new("/dev/nvidia1")));
                assert!(!view.exposes_host_path(Path::new("/dev/log")));
            }
        }
    }

    #[test]
    fn the_machine_base_is_one_value_and_each_entry_says_what_needs_it() {
        assert!(!MACHINE_BASE.is_empty(), "machine base must not be empty");
        let mut seen = std::collections::BTreeSet::new();
        for entry in MACHINE_BASE {
            let path = Path::new(entry.path);
            assert!(
                crate::check::is_absolute_plain(path),
                "base path must be absolute and plain: {}",
                entry.path
            );
            assert!(
                safe(path),
                "base path must be property-safe: {}",
                entry.path
            );
            assert!(
                !entry.path.starts_with('-'),
                "base path must never carry ignore-missing prefix: {}",
                entry.path
            );
            assert!(
                seen.insert(entry.path),
                "duplicate base path: {}",
                entry.path
            );
            assert!(
                !entry.needed_by.trim().is_empty(),
                "base entry {} must carry a clause saying what needs it",
                entry.path
            );
            assert_ne!(entry.path, "/", "base must never name /");
            assert_ne!(
                entry.path, "/etc",
                "base must name individual /etc files, never /etc whole"
            );
            for forbidden in [
                "/home", "/root", "/data", "/Users", "/tmp", "/var", "/run", "/opt", "/srv",
                "/mnt", "/media",
            ] {
                assert!(
                    !path.starts_with(forbidden),
                    "base must never name a house/user/mutable folder ({forbidden}): {}",
                    entry.path
                );
            }
        }

        // System software trees for UNIT_PATH / python3 / /bin/sh / dynamic loader are covered.
        for required in [
            "/usr",
            "/bin",
            "/sbin",
            "/lib",
            "/lib64",
            "/etc/ld.so.cache",
        ] {
            assert!(
                seen.contains(required),
                "machine base missing required system path {required}"
            );
        }

        // Every unit binds the exact paths of MACHINE_BASE (no second copy, no omission).
        let plain = plan(2_000);
        let mut card = plan(2_000);
        card.request.bounds.device = Some("nvidia0".into());
        for current in [&plain, &card] {
            let args = held_service(current, Path::new("/journal"));
            let view = UnitMountView::parse(&args);
            let non_order_ro: Vec<String> = view
                .ro_binds
                .iter()
                .filter(|p| !p.starts_with(&current.request.mirror))
                .map(|p| p.display().to_string())
                .collect();
            let base_list: Vec<String> = MACHINE_BASE
                .iter()
                .map(|entry| entry.path.to_string())
                .collect();
            assert_eq!(non_order_ro, base_list);
        }
    }

    #[test]
    fn a_plain_unit_and_a_card_unit_are_built_by_one_function() {
        let plain = plan(2_000);
        let mut card = plan(2_000);
        card.request.bounds.device = Some("nvidia1".into());

        let plain_view = unit_view(&plain, SocketWall::for_bounds(&plain.request.bounds));
        let card_view = unit_view(&card, SocketWall::for_bounds(&card.request.bounds));

        // Both views come from `unit_view` and match what `held_service` emits.
        let plain_args = held_service(&plain, Path::new("/journal"));
        let card_args = held_service(&card, Path::new("/journal"));
        for prop in &plain_view {
            assert!(plain_args.contains(&format!("--property={prop}")), "{prop}");
        }
        for prop in &card_view {
            assert!(card_args.contains(&format!("--property={prop}")), "{prop}");
        }

        // Strip only the device-specific entries; the empty root, kernel views, private /run &
        // /var/run, machine base, and order binds are identical between plain and card units.
        let strip_device = |props: &[String]| -> Vec<String> {
            props
                .iter()
                .filter(|p| {
                    !p.starts_with("PrivateDevices=")
                        && !p.starts_with("DevicePolicy=")
                        && !p.starts_with("DeviceAllow=")
                        && !p.starts_with("TemporaryFileSystem=/dev/shm:")
                        && !p.starts_with("InaccessiblePaths=-/dev/log")
                })
                .cloned()
                .collect()
        };
        assert_eq!(strip_device(&plain_view), strip_device(&card_view));

        // Verify the exact device-specific difference.
        assert!(plain_view.contains(&"PrivateDevices=yes".to_string()));
        assert!(plain_view.contains(&format!("TemporaryFileSystem={PLAIN_SHM_MOUNT}")));
        assert!(card_view.contains(&"DevicePolicy=closed".to_string()));
        assert!(card_view.contains(&"DeviceAllow=/dev/nvidia1 rw".to_string()));
        assert!(card_view.contains(&format!("TemporaryFileSystem={CARD_SHM_MOUNT}")));
        assert!(card_view.contains(&"InaccessiblePaths=-/dev/log".to_string()));
    }

    #[test]
    fn a_named_path_that_cannot_be_bound_refuses_the_start_and_says_the_path() {
        // 1. Controlled backend (`Sliced`): manager refuses a named bind path and says the path.
        for (label, device, missing) in [
            ("plain", None, "/etc/ld.so.cache"),
            ("card", Some("nvidia1".to_string()), "/etc/localtime"),
        ] {
            let refusal = format!("Failed to mount {missing}: No such file or directory");
            let programs = programs(&refusal);
            let place = tempfile::tempdir().unwrap();
            let mut request = plan(2_000).request;
            request.key = Id::of(
                Purpose::new("test.host.job.unit.refused_bind"),
                &[label.as_bytes()],
            );
            request.bounds.device = device;
            request.mirror = place.path().join("mirror");
            request.scratch = place.path().join("scratch");
            fs::create_dir_all(request.mirror.join("bin")).unwrap();
            fs::write(request.mirror.join("bin/job"), b"job").unwrap();
            fs::write(request.mirror.join("input"), b"input").unwrap();
            fs::create_dir(&request.scratch).unwrap();

            let control = JobControl::open(&place.path().join("journal")).unwrap();
            let failed = match control.launch(&request, Moment(1_000), &Sliced) {
                Err(Error::Failed(failed)) => failed,
                other => panic!("{label}: expected Error::Failed, got {other:?}"),
            };
            assert!(
                failed.stderr.contains(missing) && failed.to_string().contains(missing),
                "{label}: failure must name {missing}: {failed}"
            );
            let log = fs::read_to_string(programs.path().join("log")).unwrap();
            let systemd_run_lines: Vec<_> = log
                .lines()
                .filter(|line| line.starts_with("systemd-run "))
                .collect();
            assert_eq!(
                systemd_run_lines.len(),
                1,
                "{label}: must never retry with weaker walls: {log}"
            );
            assert!(
                systemd_run_lines[0].contains(&format!("--property=BindReadOnlyPaths={missing}")),
                "{label}: bind must carry no ignore-missing prefix: {}",
                systemd_run_lines[0]
            );
            assert!(
                !log.lines().any(|line| line.starts_with("systemctl start ")),
                "{label}: refused unit must never start: {log}"
            );
            let slice = format!("oneiron-job-{}.slice", request.key.to_hex());
            assert!(
                log.contains(&format!("\nstopped {slice}\n")),
                "{label}: disarm must stop the slice: {log}"
            );
            assert_eq!(
                control.end(request.key).unwrap().unwrap().cause,
                Cause::Failed
            );
            assert!(
                control
                    .failed(request.key)
                    .unwrap()
                    .unwrap()
                    .contains(missing),
                "{label}: kept failure must say {missing}"
            );
        }

        // 2. Host-side pre-check (`check_bindable`) refuses a missing named path before arm/exec
        //    and names the exact path.
        let place = tempfile::tempdir().unwrap();
        let absent = place.path().join("moved-after-upgrade/lib.so");
        let err = check_bindable([absent.clone()]).unwrap_err();
        let absent_str = absent.display().to_string();
        assert!(err.command.contains(&absent_str), "{err}");
        assert!(err.stderr.contains(&absent_str), "{err}");
        assert!(err.to_string().contains(&absent_str), "{err}");

        struct MissingBind(PathBuf);
        impl Backend for MissingBind {
            fn isolate(&self, _plan: &Plan) -> Result<(), Error> {
                check_bindable([self.0.clone()]).map_err(Error::Failed)
            }
            fn arm(&self, _plan: &Plan, _recorder: &Path) -> Result<(), Error> {
                panic!("arm must not run when a named path cannot be bound");
            }
            fn exec(&self, _plan: &Plan) -> Result<(), Error> {
                panic!("exec must not run when a named path cannot be bound");
            }
            fn observe(&self, _plan: &Plan) -> Result<Observation, Error> {
                Ok(Observation::Unknown)
            }
            fn stop(&self, _plan: &Plan) -> Result<(), Error> {
                Ok(())
            }
            fn disarm(&self, _plan: &Plan) -> Result<(), Error> {
                Ok(())
            }
        }

        let mut request = plan(2_000).request;
        request.key = Id::of(Purpose::new("test.host.job.unit.missing_bind"), &[]);
        request.mirror = place.path().join("mirror");
        request.scratch = place.path().join("scratch");
        fs::create_dir_all(request.mirror.join("bin")).unwrap();
        fs::write(request.mirror.join("bin/job"), b"job").unwrap();
        fs::write(request.mirror.join("input"), b"input").unwrap();
        fs::create_dir(&request.scratch).unwrap();
        let control = JobControl::open(&place.path().join("journal")).unwrap();
        let failed = match control.launch(&request, Moment(1_000), &MissingBind(absent)) {
            Err(Error::Failed(failed)) => failed,
            other => panic!("expected Error::Failed, got {other:?}"),
        };
        assert!(failed.to_string().contains(&absent_str), "{failed}");
        assert_eq!(
            control.end(request.key).unwrap().unwrap().cause,
            Cause::Failed
        );
        assert!(
            control
                .failed(request.key)
                .unwrap()
                .unwrap()
                .contains(&absent_str)
        );
    }

    #[test]
    fn the_proof_walks_the_whole_view_from_the_root_and_judges_it_by_the_printed_list_alone() {
        let script_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../hosts/home/tests/train_order_on_a_card.sh");
        let script = fs::read_to_string(&script_path)
            .unwrap_or_else(|e| panic!("read {}: {e}", script_path.display()));

        let extract = |marker: &str| -> String {
            let start = script
                .find(marker)
                .unwrap_or_else(|| panic!("missing {marker}"));
            let body = &script[start + marker.len()..];
            let end = body.find("\nPY\n").expect("missing closing PY heredoc");
            body[..end].to_string()
        };
        let prove_py = extract("cat > \"$T/prove.py\" <<'PY'\n");
        let talk_py = extract("cat > \"$T/talk.py\" <<'PY'\n");

        // talk.py obtains MACHINE_BASE from `oneiron unit-base`, prints it, walks BOTH the card
        // unit and the unit that names no card, and judges each by the printed list alone.
        assert!(
            talk_py.contains("oneiron(\"unit-base\")"),
            "reads single base value"
        );
        assert!(
            talk_py.contains("\"base\": machine_base"),
            "prints judged base"
        );
        assert!(
            talk_py.contains("card_settings")
                && talk_py.contains("plain_settings")
                && talk_py.matches("\"walk_view\": True").count() >= 2,
            "must walk both the card unit and the plain unit"
        );
        assert!(
            talk_py.contains("judge_view(view[\"seen\"], flat_named)"),
            "judges walked paths against printed flat_named list alone"
        );

        let tmp = tempfile::tempdir().unwrap();
        let prove_file = tmp.path().join("prove.py");
        let talk_file = tmp.path().join("talk.py");
        fs::write(&prove_file, &prove_py).unwrap();
        fs::write(&talk_file, &talk_py).unwrap();

        // Pass the exact MACHINE_BASE value as JSON to Python — the judge takes only this printed
        // list (plus order and device/kernel entries), never the view's Rust code.
        let base_json = format!(
            "[{}]",
            MACHINE_BASE
                .iter()
                .map(|e| format!("{{\"path\":{:?},\"needed_by\":{:?}}}", e.path, e.needed_by))
                .collect::<Vec<_>>()
                .join(",")
        );

        let py_check = r#"
import importlib.util, json, os, py_compile, sys

prove_file, talk_file, work, base_json = sys.argv[1:]
py_compile.compile(prove_file, doraise=True)
py_compile.compile(talk_file, doraise=True)

def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod

prove = load("prove", prove_file)
talk = load("talk", talk_file)
machine_base = json.loads(base_json)

# Build a synthetic unit root containing ONLY named entries (machine base, kernel/device dirs,
# empty /run /var/run /dev/shm, one staged order, and one scratch).
root = os.path.join(work, "unit-root")
home_dir = "home"
stage_rel = f"{home_dir}/oneiron-card.test/mirror/train/spec1"
scratch_rel = f"{home_dir}/oneiron-card.test/disk/scratch/attempt1"
for rel_dir in [
    "usr/bin", "bin", "sbin", "lib", "lib64", "etc", "proc", "sys", "dev/shm",
    "run", "var/run", f"{stage_rel}/run/scripts", f"{scratch_rel}/cuda-cache",
]:
    os.makedirs(os.path.join(root, rel_dir), exist_ok=True)
for rel_file in [
    "etc/ld.so.cache", "etc/localtime", "etc/nsswitch.conf",
    f"{stage_rel}/start", f"{stage_rel}/run/rows.jsonl",
    f"{stage_rel}/run/settings.json", f"{stage_rel}/run/scripts/prove.py",
    f"{scratch_rel}/told.safetensors",
]:
    with open(os.path.join(root, rel_file), "w") as f:
        f.write("ok\n")

# Build the printed list from the host side (order + device + kernel + machine_base).
host_stage = os.path.join(root, stage_rel)
host_scratch = os.path.join(root, scratch_rel)
logical_order = [
    "/" + os.path.relpath(p, root)
    for p in talk.order_named_entries(host_stage, host_scratch)
]
named = sorted(set(
    logical_order
    + ["/dev", "/run", "/var/run", "/dev/shm", "/proc", "/sys"]
    + [e["path"] for e in machine_base]
))
stop_dirs = sorted({
    e["path"] for e in machine_base if os.path.isdir(os.path.join(root, e["path"].lstrip("/")))
} | {"/proc", "/sys", "/dev"})

# 1. Clean unit (both card and plain): outside must be 0, empty_private empty.
walked = prove.walk_view(root, stop_dirs=stop_dirs, mountinfo=None)
outside = talk.judge_view(walked["seen"], named)
assert outside == [], f"expected outside: 0 on clean view, got {outside}"
assert walked["empty_private"] == {"/run": [], "/var/run": [], "/dev/shm": []}, walked["empty_private"]

# 2. Unnamed sibling inside a parent folder (/etc/shadow, sibling user dir, /data/app, unpinned mirror file):
#    the judge MUST report every one of them outside.
for extra_dir, extra_file in [
    ("etc", "shadow"),
    (home_dir, "other-user"),
    ("data/app/tmp", "worker.sock"),
    (f"{home_dir}/oneiron-card.test/mirror", "unpinned.txt"),
    (f"{home_dir}/oneiron-card.test/disk/scratch", "other-order"),
]:
    os.makedirs(os.path.join(root, extra_dir), exist_ok=True)
    with open(os.path.join(root, extra_dir, extra_file), "w") as f:
        f.write("leak\n")

leaked = prove.walk_view(root, stop_dirs=stop_dirs, mountinfo=None)
outside_leaked = talk.judge_view(leaked["seen"], named)
for expected_bad in [
    "/etc/shadow",
    f"/{home_dir}/other-user",
    "/data",
    "/data/app/tmp/worker.sock",
    f"/{home_dir}/oneiron-card.test/mirror/unpinned.txt",
    f"/{home_dir}/oneiron-card.test/disk/scratch/other-order",
]:
    assert expected_bad in outside_leaked, f"missing expected leak {expected_bad} in {outside_leaked}"

# 3. judge_view refuses '/' in the printed list so nothing can cheat by naming root.
try:
    talk.judge_view(["/anything"], ["/"])
    raise AssertionError("judge_view must reject '/' in named list")
except ValueError:
    pass

print("ok")
"#;

        let out = command_output(
            "python3",
            &[
                "-I",
                "-B",
                "-c",
                py_check,
                prove_file.to_str().unwrap(),
                talk_file.to_str().unwrap(),
                tmp.path().to_str().unwrap(),
                &base_json,
            ],
        );
        assert!(
            out.status.success(),
            "python view walk check failed: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn the_proof_plants_a_name_under_the_root_that_the_unit_does_not_see() {
        let script_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../hosts/home/tests/train_order_on_a_card.sh");
        let script = fs::read_to_string(&script_path)
            .unwrap_or_else(|e| panic!("read {}: {e}", script_path.display()));

        let extract = |marker: &str| -> String {
            let start = script
                .find(marker)
                .unwrap_or_else(|| panic!("missing {marker}"));
            let body = &script[start + marker.len()..];
            let end = body.find("\nPY\n").expect("missing closing PY heredoc");
            body[..end].to_string()
        };
        let prove_py = extract("cat > \"$T/prove.py\" <<'PY'\n");
        let talk_py = extract("cat > \"$T/talk.py\" <<'PY'\n");

        // Verify the script plants under `/`, passes it to both units, and removes it on exit and
        // in bash's clean() trap.
        assert!(
            talk_py.contains("plant_under_root(\"/\""),
            "talk.py must plant a random folder under / before starting units"
        );
        assert!(
            talk_py.contains("remove_planted(planted, planted_sock)"),
            "talk.py must remove the planted folder after"
        );
        assert!(
            script.contains("planted.path") && script.contains("/oneiron-planted-*"),
            "bash clean() trap must also remove the planted folder"
        );

        let tmp = tempfile::tempdir().unwrap();
        let prove_file = tmp.path().join("prove.py");
        let talk_file = tmp.path().join("talk.py");
        fs::write(&prove_file, &prove_py).unwrap();
        fs::write(&talk_file, &talk_py).unwrap();

        let py_check = r#"
import importlib.util, os, stat, sys

prove_file, talk_file, work = sys.argv[1:]

def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod

prove = load("prove", prove_file)
talk = load("talk", talk_file)

fake_root = os.path.join(work, "root")
os.makedirs(fake_root)
rec = os.path.join(work, "planted.path")

planted, sock = talk.plant_under_root(fake_root, record_file=rec)
try:
    # Random name directly under root, world-r/w file and listening socket.
    assert os.path.dirname(planted["dir"]) == fake_root
    assert os.path.basename(planted["dir"]).startswith("oneiron-planted-")
    assert open(rec).read().strip() == planted["dir"]
    assert stat.S_IMODE(os.stat(planted["file"]).st_mode) == 0o666
    sock_st = os.lstat(planted["socket"])
    assert stat.S_ISSOCK(sock_st.st_mode)
    assert stat.S_IMODE(sock_st.st_mode) == 0o666

    # Unwalled probe sees folder, file, socket, and gets an answer from the listening socket.
    unwalled = prove.probe_planted(planted)
    assert unwalled["dir_seen"] is True, unwalled
    assert unwalled["file_seen"] is True, unwalled
    assert unwalled["socket_seen"] is True, unwalled
    assert unwalled["socket_answered"] is True, unwalled

    # Walled probe (paths absent from the unit's empty-root view) sees neither file nor socket.
    absent = {
        "dir": os.path.join(work, "nonexistent-planted"),
        "file": os.path.join(work, "nonexistent-planted", "secret.txt"),
        "socket": os.path.join(work, "nonexistent-planted", "listen.sock"),
    }
    walled = prove.probe_planted(absent)
    assert walled["dir_seen"] is False, walled
    assert walled["file_seen"] is False, walled
    assert walled["socket_seen"] is False, walled
    assert walled["socket_answered"] is False, walled
finally:
    talk.remove_planted(planted, sock)

assert not os.path.exists(planted["dir"]), "planted folder must be removed after"
print("ok")
"#;

        let out = command_output(
            "python3",
            &[
                "-I",
                "-B",
                "-c",
                py_check,
                prove_file.to_str().unwrap(),
                talk_file.to_str().unwrap(),
                tmp.path().to_str().unwrap(),
            ],
        );
        assert!(
            out.status.success(),
            "python planted check failed: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Like [`Sliced`], but backed by a [`Linux`] instance configured with Owner-named readable paths.
    struct SlicedWith(Linux);

    impl Backend for SlicedWith {
        fn isolate(&self, plan: &Plan) -> Result<(), Error> {
            slice(plan)
        }
        fn arm(&self, plan: &Plan, recorder: &Path) -> Result<(), Error> {
            self.0.arm(plan, recorder)
        }
        fn exec(&self, plan: &Plan) -> Result<(), Error> {
            self.0.exec(plan)
        }
        fn observe(&self, plan: &Plan) -> Result<Observation, Error> {
            self.0.observe(plan)
        }
        fn stop(&self, plan: &Plan) -> Result<(), Error> {
            self.0.stop(plan)
        }
        fn disarm(&self, plan: &Plan) -> Result<(), Error> {
            self.0.disarm(plan)
        }
        fn set_owner_readable(&self, paths: Vec<PathBuf>) {
            self.0.set_owner_readable(paths);
        }
    }

    /// Stand-ins where `systemd-run` succeeds (exit 0) and logs every call.
    fn succeeding_programs() -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for (name, script) in [
            ("busctl", ""),
            ("systemd-run", ""),
            ("systemctl", SYSTEMCTL),
        ] {
            write_stand_in(&folder.path().join(name), script);
        }
        STAND_INS.set(Some(folder.path().to_path_buf()));
        folder
    }

    #[test]
    fn a_path_the_machines_owner_names_stands_in_every_units_view_read_only() {
        let place = tempfile::tempdir().unwrap();
        let owner_dir = place.path().join("owner-shared");
        fs::create_dir(&owner_dir).unwrap();
        let journal = place.path().join("journal");
        fs::create_dir(&journal).unwrap();

        let plain = plan(2_000);
        let mut card = plan(2_000);
        card.request.bounds.device = Some("nvidia1".into());

        let expected_ro = format!("--property=BindReadOnlyPaths={}", owner_dir.display());
        let forbidden_rw = format!("--property=BindPaths={}", owner_dir.display());
        let forbidden_opt = format!("--property=BindReadOnlyPaths=-{}", owner_dir.display());

        // 1. Both a plain unit and a card unit receive the Owner-named path strictly read-only
        //    from the one view function (`unit_view_with_owner_readable`), with no `-` prefix,
        //    while every unnamed host path stays hidden and only scratch stays writable.
        for (label, unit) in [("plain", &plain), ("card", &card)] {
            let sockets = SocketWall::for_bounds(&unit.request.bounds);
            let args = held_service_with_owner_readable(
                unit,
                &journal,
                sockets,
                &KernelCache::None,
                std::slice::from_ref(&owner_dir),
            );
            let sep = args.iter().position(|a| a == "--").unwrap();
            assert!(
                args[..sep].contains(&expected_ro),
                "{label}: unit view must bind Owner-named path read-only: {args:?}"
            );
            assert!(
                !args[..sep].contains(&forbidden_rw),
                "{label}: Owner-named path must never be bound writable: {args:?}"
            );
            assert!(
                !args[..sep].contains(&forbidden_opt),
                "{label}: Owner-named path bind must not be optional (`-`): {args:?}"
            );

            let view = UnitMountView::parse(&args);
            assert!(
                view.ro_binds.contains(&owner_dir),
                "{label}: Owner-named path must stand in ro_binds"
            );
            assert_eq!(
                view.rw_binds,
                vec![PathBuf::from("/scratch")],
                "{label}: only scratch is writable"
            );
            assert!(
                view.exposes_host_path(&owner_dir),
                "{label}: Owner-named folder must be visible"
            );
            assert!(
                view.exposes_host_path(&owner_dir.join("weights.bin")),
                "{label}: files inside Owner-named folder must be visible"
            );
            assert!(
                !view.exposes_host_path(&place.path().join("unnamed-sibling")),
                "{label}: unnamed sibling must stay hidden"
            );
            assert!(
                !view.exposes_host_path(Path::new("/etc/shadow")),
                "{label}: unnamed host files must stay hidden"
            );
        }

        // 2. End-to-end through `Linux::arm` after `Backend::set_owner_readable` on both unit kinds.
        let programs = succeeding_programs();
        let linux = Linux::new();
        linux.set_owner_readable(vec![owner_dir.clone()]);
        let now = Moment(now_ms().unwrap());
        for (idx, device) in [None, Some("nvidia1".to_string())].into_iter().enumerate() {
            let mut req = plan(2_000).request;
            req.key = Id::of(Purpose::new("test.owner.readable.view"), &[&[idx as u8]]);
            req.bounds.device = device;
            req.bounds.maximum_ms = 60_000;
            let live = crate::bind(req, now).unwrap();
            let unit_journal = place.path().join(format!("j-{idx}"));
            fs::create_dir(&unit_journal).unwrap();
            linux
                .arm(&live, &unit_journal)
                .expect("arming with existing Owner-named path succeeds");
            let log = fs::read_to_string(programs.path().join("log")).unwrap();
            let line = log
                .lines()
                .find(|l| l.starts_with(&format!("systemd-run --unit={} ", live.unit)))
                .expect("systemd-run armed the service");
            assert!(
                line.contains(&expected_ro),
                "systemd-run must pass read-only bind for Owner-named path: {line}"
            );
            assert!(
                !line.contains(&forbidden_rw),
                "systemd-run must never pass writable bind for Owner-named path: {line}"
            );
        }

        // 3. The walk (`train_order_on_a_card.sh`) counts an Owner-named path as named while still
        //    flagging unnamed siblings outside.
        let script_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../hosts/home/tests/train_order_on_a_card.sh");
        let script = fs::read_to_string(&script_path)
            .unwrap_or_else(|e| panic!("read {}: {e}", script_path.display()));
        let extract = |marker: &str| -> String {
            let start = script
                .find(marker)
                .unwrap_or_else(|| panic!("missing {marker}"));
            let body = &script[start + marker.len()..];
            let end = body.find("\nPY\n").expect("missing closing PY heredoc");
            body[..end].to_string()
        };
        let prove_py = extract("cat > \"$T/prove.py\" <<'PY'\n");
        let talk_py = extract("cat > \"$T/talk.py\" <<'PY'\n");
        assert!(
            talk_py.contains("machine.unit_readable_paths")
                && talk_py.contains("owner_readable_paths"),
            "talk.py must read machine.unit_readable_paths for the printed named list"
        );

        let walk_tmp = tempfile::tempdir().unwrap();
        let prove_file = walk_tmp.path().join("prove.py");
        let talk_file = walk_tmp.path().join("talk.py");
        fs::write(&prove_file, &prove_py).unwrap();
        fs::write(&talk_file, &talk_py).unwrap();

        let base_json = format!(
            "[{}]",
            MACHINE_BASE
                .iter()
                .map(|e| format!("{{\"path\":{:?},\"needed_by\":{:?}}}", e.path, e.needed_by))
                .collect::<Vec<_>>()
                .join(",")
        );

        let py_check = r#"
import importlib.util, json, os, sys

prove_file, talk_file, work, base_json = sys.argv[1:]

def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod

prove = load("prove", prove_file)
talk = load("talk", talk_file)
machine_base = json.loads(base_json)

root = os.path.join(work, "unit-root")
stage_rel = "srv/unit-run/mirror/train/spec1"
scratch_rel = "srv/unit-run/disk/scratch/attempt1"
owner_rel = "opt/owner-shared"
for rel_dir in [
    "usr/bin", "bin", "sbin", "lib", "lib64", "etc", "proc", "sys", "dev/shm",
    "run", "var/run", f"{stage_rel}/run/scripts", f"{scratch_rel}/cuda-cache", owner_rel,
]:
    os.makedirs(os.path.join(root, rel_dir), exist_ok=True)
for rel_file in [
    "etc/ld.so.cache", "etc/localtime", "etc/nsswitch.conf",
    f"{stage_rel}/start", f"{stage_rel}/run/rows.jsonl",
    f"{stage_rel}/run/settings.json", f"{stage_rel}/run/scripts/prove.py",
    f"{scratch_rel}/told.safetensors",
    f"{owner_rel}/weights.bin",
]:
    with open(os.path.join(root, rel_file), "w") as f:
        f.write("ok\n")

host_stage = os.path.join(root, stage_rel)
host_scratch = os.path.join(root, scratch_rel)
owner_named = ["/opt/owner-shared"]

by_source, flat_host = talk.build_named_list(host_stage, host_scratch, machine_base, owner_named)
assert by_source["owner"] == owner_named, by_source
assert "/opt/owner-shared" in flat_host, flat_host

logical_named = sorted(set(
    ["/" + os.path.relpath(p, root) for p in by_source["order"]]
    + by_source["device"]
    + by_source["kernel"]
    + by_source["base"]
    + by_source["owner"]
))
stop_dirs = sorted({
    e["path"] for e in machine_base if os.path.isdir(os.path.join(root, e["path"].lstrip("/")))
} | {"/opt/owner-shared", "/proc", "/sys", "/dev"})

# With Owner-named path included: outside is 0 (the walk counts it as named).
walked = prove.walk_view(root, stop_dirs=stop_dirs, mountinfo=None)
outside = talk.judge_view(walked["seen"], logical_named)
assert outside == [], f"Owner-named path must count as named, got outside={outside}"

# Without Owner-named path (row 1's list): the path is reported outside.
_, row1_flat = talk.build_named_list(host_stage, host_scratch, machine_base)
logical_row1 = sorted(set(
    ["/" + os.path.relpath(p, root) for p in by_source["order"]]
    + by_source["device"]
    + by_source["kernel"]
    + by_source["base"]
))
assert "/opt/owner-shared" not in row1_flat
outside_row1 = talk.judge_view(walked["seen"], logical_row1)
assert "/opt/owner-shared" in outside_row1, f"expected /opt/owner-shared outside without owner list: {outside_row1}"

# An unnamed sibling next to the Owner-named path is still reported outside.
with open(os.path.join(root, "opt", "unnamed-secret"), "w") as f:
    f.write("leak\n")
walked_leak = prove.walk_view(root, stop_dirs=stop_dirs, mountinfo=None)
outside_leak = talk.judge_view(walked_leak["seen"], logical_named)
assert outside_leak == ["/opt/unnamed-secret"], f"expected unnamed sibling outside, got {outside_leak}"

print("ok")
"#;

        let out = command_output(
            "python3",
            &[
                "-I",
                "-B",
                "-c",
                py_check,
                prove_file.to_str().unwrap(),
                talk_file.to_str().unwrap(),
                walk_tmp.path().to_str().unwrap(),
                &base_json,
            ],
        );
        assert!(
            out.status.success(),
            "python owner-readable walk check failed: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn with_the_setting_unset_a_units_view_is_row_ones() {
        let plain = plan(2_000);
        let mut card = plan(2_000);
        card.request.bounds.device = Some("nvidia1".into());
        let journal = Path::new("/journal");

        // Fresh `Linux::new()` starts with no Owner-named paths (default: nothing more).
        let linux = Linux::new();
        assert!(linux.owner_readable().is_empty());

        for unit in [&plain, &card] {
            let sockets = SocketWall::for_bounds(&unit.request.bounds);
            assert_eq!(
                unit_view_with_owner_readable(unit, sockets, &linux.owner_readable()),
                unit_view(unit, sockets),
                "with the Setting unset, unit_view must match row 1's byte-for-byte"
            );
            assert_eq!(
                held_service_with_owner_readable(
                    unit,
                    journal,
                    sockets,
                    &KernelCache::for_plan(unit),
                    &linux.owner_readable(),
                ),
                held_service(unit, journal),
                "with the Setting unset, held_service must match row 1's byte-for-byte"
            );
        }

        // Clearing back to empty after setting paths restores row 1's view identically.
        linux.set_owner_readable(vec![PathBuf::from("/opt/shared")]);
        linux.set_owner_readable(Vec::new());
        assert!(linux.owner_readable().is_empty());
        let card_sockets = SocketWall::for_bounds(&card.request.bounds);
        assert_eq!(
            unit_view_with_owner_readable(&card, card_sockets, &linux.owner_readable()),
            unit_view(&card, card_sockets)
        );
        assert_eq!(
            held_service_with_owner_readable(
                &card,
                journal,
                card_sockets,
                &KernelCache::for_plan(&card),
                &linux.owner_readable(),
            ),
            held_service(&card, journal)
        );
    }

    #[test]
    fn a_path_the_owner_names_that_cannot_be_bound_refuses_the_start_and_says_the_path() {
        let make_request = |place: &Path, tag: u8, device: Option<&str>| -> Request {
            let mut req = plan(2_000).request;
            req.key = Id::of(Purpose::new("test.owner.readable.refuse"), &[&[tag]]);
            req.bounds.device = device.map(String::from);
            req.mirror = place.join("mirror");
            req.scratch = place.join(format!("scratch-{tag}"));
            fs::create_dir_all(req.mirror.join("bin")).unwrap();
            fs::write(req.mirror.join("bin/job"), b"job").unwrap();
            fs::write(req.mirror.join("input"), b"input").unwrap();
            fs::create_dir(&req.scratch).unwrap();
            req
        };

        // 1. Missing host path: refuses start before `systemd-run`/`systemctl start`, disarms
        //    the slice, records `Cause::Failed`, and names the path (both plain and card units).
        for (idx, device) in [None, Some("nvidia1")].into_iter().enumerate() {
            let programs = succeeding_programs();
            let place = tempfile::tempdir().unwrap();
            let missing = place.path().join("owner-missing-folder");
            let req = make_request(place.path(), idx as u8, device);
            let control = JobControl::open(&place.path().join("journal")).unwrap();
            let backend = SlicedWith(Linux::with_owner_readable(vec![missing.clone()]));
            let failed = match control.launch(&req, Moment(1_000), &backend) {
                Err(Error::Failed(failed)) => failed,
                other => panic!("expected Failed for missing path, got {other:?}"),
            };
            let missing_str = missing.display().to_string();
            assert!(
                failed.to_string().contains(&missing_str),
                "failure must name the missing path {missing_str}: {failed}"
            );
            let log = fs::read_to_string(programs.path().join("log")).unwrap();
            assert!(
                !log.lines().any(|l| l.starts_with("systemctl start ")),
                "refused unit must never start: {log}"
            );
            let slice = format!("oneiron-job-{}.slice", req.key.to_hex());
            assert!(
                log.contains(&format!("\nstopped {slice}\n")),
                "disarm must stop the slice: {log}"
            );
            assert_eq!(control.end(req.key).unwrap().unwrap().cause, Cause::Failed);
            assert!(
                control
                    .failed(req.key)
                    .unwrap()
                    .unwrap()
                    .contains(&missing_str),
                "kept failure must name {missing_str}"
            );
        }

        // 2. Existing path whose bind the service manager refuses: refuses start, never retries
        //    without the bind, disarms the slice, and says the path.
        {
            let place = tempfile::tempdir().unwrap();
            let existing = place.path().join("owner-refused-by-manager");
            fs::create_dir(&existing).unwrap();
            let refused_msg = format!(
                "Failed to bind {}: Operation not permitted",
                existing.display()
            );
            let programs = programs(&refused_msg);
            let req = make_request(place.path(), 10, Some("nvidia1"));
            let control = JobControl::open(&place.path().join("journal")).unwrap();
            let backend = SlicedWith(Linux::with_owner_readable(vec![existing.clone()]));
            let failed = match control.launch(&req, Moment(1_000), &backend) {
                Err(Error::Failed(failed)) => failed,
                other => panic!("expected Failed when manager refuses bind, got {other:?}"),
            };
            let existing_str = existing.display().to_string();
            assert!(
                failed.stderr.contains(&existing_str),
                "stderr must name the path: {}",
                failed.stderr
            );
            assert!(
                failed.to_string().contains(&existing_str),
                "failure display must name the path: {failed}"
            );
            let log = fs::read_to_string(programs.path().join("log")).unwrap();
            let systemd_run_lines: Vec<_> = log
                .lines()
                .filter(|l| l.starts_with("systemd-run "))
                .collect();
            assert_eq!(
                systemd_run_lines.len(),
                1,
                "must never retry without the bind: {log}"
            );
            assert!(
                systemd_run_lines[0]
                    .contains(&format!("--property=BindReadOnlyPaths={existing_str}")),
                "systemd-run call must pass mandatory read-only bind for {existing_str}: {}",
                systemd_run_lines[0]
            );
            assert!(
                !log.lines().any(|l| l.starts_with("systemctl start ")),
                "refused unit must never start: {log}"
            );
            assert_eq!(control.end(req.key).unwrap().unwrap().cause, Cause::Failed);
        }

        // 3. Unsafe / non-absolute path: refused naming the path.
        for (idx, bad) in [
            PathBuf::from("relative/folder"),
            PathBuf::from("/"),
            PathBuf::from("/opt/../etc"),
            PathBuf::from("/bad:colon"),
            PathBuf::from("/path with space"),
        ]
        .into_iter()
        .enumerate()
        {
            let _programs = succeeding_programs();
            let place = tempfile::tempdir().unwrap();
            let req = make_request(place.path(), 20 + idx as u8, None);
            let control = JobControl::open(&place.path().join("journal")).unwrap();
            let backend = SlicedWith(Linux::with_owner_readable(vec![bad.clone()]));
            let failed = match control.launch(&req, Moment(1_000), &backend) {
                Err(Error::Failed(failed)) => failed,
                other => panic!("expected Failed for bad path {bad:?}, got {other:?}"),
            };
            let bad_str = bad.display().to_string();
            assert!(
                failed.to_string().contains(&bad_str),
                "failure must name bad path {bad_str}: {failed}"
            );
            assert_eq!(control.end(req.key).unwrap().unwrap().cause, Cause::Failed);
        }

        // 4. Path overlapping the private recorder directory: refused naming the path.
        {
            let _programs = succeeding_programs();
            let place = tempfile::tempdir().unwrap();
            let req = make_request(place.path(), 30, None);
            let journal_dir = place.path().join("journal");
            let control = JobControl::open(&journal_dir).unwrap();
            let backend = SlicedWith(Linux::with_owner_readable(vec![journal_dir.clone()]));
            let failed = match control.launch(&req, Moment(1_000), &backend) {
                Err(Error::Failed(failed)) => failed,
                other => panic!("expected Failed for recorder overlap, got {other:?}"),
            };
            let journal_str = journal_dir.display().to_string();
            assert!(
                failed.to_string().contains(&journal_str),
                "failure must name overlapping path {journal_str}: {failed}"
            );
            assert_eq!(control.end(req.key).unwrap().unwrap().cause, Cause::Failed);
        }
    }

    #[test]
    fn a_units_host_acts_are_not_set_up_inside_its_view() {
        let plain = plan(2_000);
        let mut card = plan(2_000);
        card.request.bounds.device = Some("nvidia1".into());
        let journal = Path::new("/journal");

        // 1. Neither a plain unit nor a card unit puts any host act (recorder, cutoff, or any
        //    Exec* property) inside `<unit>.service`'s mount namespace view; instead the service
        //    wires `OnSuccess=` and `OnFailure=` to two distinct host recorder services, while the
        //    job's mount view stays unchanged and never exposes `/journal`.
        for (label, current) in [("plain", &plain), ("card", &card)] {
            let service_args = held_service(current, journal);
            let sep = service_args.iter().position(|a| a == "--").unwrap();
            let props: Vec<&str> = service_args[..sep]
                .iter()
                .filter_map(|a| a.strip_prefix("--property="))
                .collect();

            for exec_prop in [
                "ExecStartPre=",
                "ExecStartPost=",
                "ExecStop=",
                "ExecStopPost=",
                "ExecReload=",
                "ExecCondition=",
            ] {
                assert!(
                    !props.iter().any(|p| p.starts_with(exec_prop)),
                    "{label}: job service must carry no {exec_prop} inside its mount view: {props:?}"
                );
            }
            let expected_ok = format!("OnSuccess={}-record-ok.service", current.unit);
            let expected_fail = format!("OnFailure={}-record-fail.service", current.unit);
            assert!(
                props.contains(&expected_ok.as_str()),
                "{label}: missing {expected_ok} in {props:?}"
            );
            assert!(
                props.contains(&expected_fail.as_str()),
                "{label}: missing {expected_fail} in {props:?}"
            );
            assert_ne!(
                RecorderTrigger::OnSuccess.service_name(&current.unit),
                RecorderTrigger::OnFailure.service_name(&current.unit),
                "OnSuccess and OnFailure must target distinct services so systemd propagates MONITOR_*"
            );

            // The job's own view is untouched and never exposes the recorder directory.
            let view = UnitMountView::parse(&service_args);
            assert!(view.private_mount_specs.contains(&EMPTY_ROOT.to_string()));
            assert!(view.mount_apivfs);
            assert_eq!(view.bind_log_sockets, Some(false));
            assert!(!view.exposes_host_path(journal));
            assert!(!view.exposes_host_path(&journal.join(format!("{}.record.sh", current.unit))));

            // 2. Both host recorder units and the cutoff unit run as separate Type=oneshot host
            //    services with NO mount-namespace walls, NO --uid, and NO --slice=<unit>.slice.
            let host_units = [
                (
                    "recorder-ok",
                    recorder_service(current, journal, RecorderTrigger::OnSuccess),
                    format!("--unit={}-record-ok", current.unit),
                    format!("/journal/{}.record.sh", current.unit),
                ),
                (
                    "recorder-fail",
                    recorder_service(current, journal, RecorderTrigger::OnFailure),
                    format!("--unit={}-record-fail", current.unit),
                    format!("/journal/{}.record.sh", current.unit),
                ),
                (
                    "cutoff",
                    cutoff_timer(current, journal, 5_000),
                    format!("--unit={}-cutoff", current.unit),
                    format!("/journal/{}.cutoff.sh", current.unit),
                ),
            ];
            for (kind, args, expected_unit, expected_script) in host_units {
                let sep = args.iter().position(|a| a == "--").unwrap();
                let head = &args[..sep];
                let cmd = &args[sep + 1..];
                assert!(head.contains(&expected_unit), "{label}/{kind}: {head:?}");
                assert!(
                    head.contains(&"--property=Type=oneshot".to_string()),
                    "{label}/{kind}: {head:?}"
                );
                assert_eq!(
                    cmd,
                    [
                        "/bin/sh".to_string(),
                        expected_script,
                        "/journal".to_string(),
                        current.unit.clone(),
                    ],
                    "{label}/{kind}: command"
                );
                for forbidden in [
                    "--uid=",
                    "--slice=",
                    "--working-directory=",
                    "--property=TemporaryFileSystem=",
                    "--property=BindPaths=",
                    "--property=BindReadOnlyPaths=",
                    "--property=MountAPIVFS=",
                    "--property=InaccessiblePaths=",
                    "--property=PrivateDevices=",
                    "--property=Protect",
                    "--property=PrivateNetwork=",
                    "--property=RestrictAddressFamilies=",
                    "--property=DevicePolicy=",
                ] {
                    assert!(
                        !head.iter().any(|a| a.starts_with(forbidden)),
                        "{label}/{kind} must run outside the job unit's mount view and slice; found {forbidden} in {head:?}"
                    );
                }
            }
        }

        // 3. `unit_job_id` parser used by `observe` while waiting for the triggered host recorder.
        assert_eq!(parse_unit_job_id("(uo) 0 \"/\""), Some(0));
        assert_eq!(
            parse_unit_job_id("(uo) 42 \"/org/freedesktop/systemd1/job/42\"\n"),
            Some(42)
        );
        assert_eq!(parse_unit_job_id("t 123"), None);

        // 4. End-to-end `Linux::arm` invokes systemd-run for the job unit, both host recorders,
        //    and the cutoff timer.
        let place = tempfile::tempdir().unwrap();
        let programs = succeeding_programs();
        let now = Moment(now_ms().unwrap());
        let mut req = plan(2_000).request;
        req.bounds.maximum_ms = 60_000;
        let live = crate::bind(req, now).unwrap();
        let unit_journal = place.path().join("journal");
        fs::create_dir(&unit_journal).unwrap();
        Linux::new()
            .arm(&live, &unit_journal)
            .expect("arming job service, host recorders, and cutoff succeeds");
        let log = fs::read_to_string(programs.path().join("log")).unwrap();
        let calls: Vec<&str> = log
            .lines()
            .filter(|l| l.starts_with("systemd-run "))
            .collect();
        assert_eq!(calls.len(), 4, "expected 4 systemd-run calls: {log}");
        assert!(calls[0].starts_with(&format!("systemd-run --unit={} ", live.unit)));
        assert!(calls[1].starts_with(&format!("systemd-run --unit={}-record-ok ", live.unit)));
        assert!(calls[2].starts_with(&format!("systemd-run --unit={}-record-fail ", live.unit)));
        assert!(calls[3].starts_with(&format!("systemd-run --unit={}-cutoff ", live.unit)));
    }

    #[test]
    fn every_host_act_a_unit_holds_is_listed_with_where_it_runs() {
        let place = tempfile::tempdir().unwrap();
        let programs = succeeding_programs();
        let now = Moment(now_ms().unwrap());

        // Validate the sweep table itself: every entry has a unique name, suffix, directive, and
        // non-empty needs clause; only the job entry runs inside the unit's view.
        let mut seen_names = std::collections::BTreeSet::new();
        let mut seen_suffixes = std::collections::BTreeSet::new();
        for act in UNIT_ACTS {
            assert!(!act.name.is_empty(), "act name must be non-empty");
            assert!(!act.unit_suffix.is_empty(), "act suffix must be non-empty");
            assert!(!act.directive.is_empty(), "act directive must be non-empty");
            assert!(!act.needs.is_empty(), "act needs must be non-empty");
            assert!(
                seen_names.insert(act.name),
                "duplicate act name {}",
                act.name
            );
            assert!(
                seen_suffixes.insert(act.unit_suffix),
                "duplicate unit suffix {}",
                act.unit_suffix
            );
            if act.name == "job-entry" {
                assert_eq!(act.placement, ActPlacement::InsideUnitView);
            } else {
                assert_eq!(
                    act.placement,
                    ActPlacement::OutsideUnitView,
                    "host act {} must run outside the unit's view",
                    act.name
                );
            }
        }

        // Sweep every unit written by `Linux::arm` for both a plain unit and a card unit, and
        // assert a 1-to-1 correspondence with `UNIT_ACTS` and zero unlisted Exec* lines.
        for (idx, device) in [None, Some("nvidia1".to_string())].into_iter().enumerate() {
            let log_path = programs.path().join("log");
            let _ = fs::remove_file(&log_path);

            let mut req = plan(2_000).request;
            req.key = Id::of(Purpose::new("test.host.job.unit.sweep"), &[&[idx as u8]]);
            req.bounds.device = device;
            req.bounds.maximum_ms = 60_000;
            let live = crate::bind(req, now).unwrap();
            let unit_journal = place.path().join(format!("j-sweep-{idx}"));
            fs::create_dir(&unit_journal).unwrap();
            Linux::new().arm(&live, &unit_journal).unwrap();

            let log = fs::read_to_string(&log_path).unwrap();
            let mut matched_suffixes = std::collections::BTreeSet::new();
            for line in log.lines().filter(|l| l.starts_with("systemd-run ")) {
                let words: Vec<&str> = line.split_whitespace().collect();
                let unit_flag = words
                    .iter()
                    .find_map(|w| w.strip_prefix("--unit="))
                    .expect("systemd-run call must specify --unit=");
                let suffix = unit_flag
                    .strip_prefix(&live.unit)
                    .map(|rest| format!("{rest}.service"))
                    .expect("unit must start with plan.unit");
                let act = UNIT_ACTS
                    .iter()
                    .find(|a| a.unit_suffix == suffix)
                    .unwrap_or_else(|| {
                        panic!("unlisted unit act {suffix} in systemd-run call: {line}")
                    });
                assert!(
                    matched_suffixes.insert(act.unit_suffix),
                    "duplicate invocation for {}",
                    act.unit_suffix
                );

                let sep = words.iter().position(|w| *w == "--").unwrap();
                let props = &words[..sep];
                let cmd = &words[sep + 1..];
                // No unit carries extra inline Exec* properties (ExecStartPre/Post, ExecStop*,
                // ExecReload, ExecCondition): every act is accounted for by its unit's ExecStart.
                for prop in props {
                    if let Some(p) = prop.strip_prefix("--property=") {
                        assert!(
                            !p.starts_with("Exec"),
                            "unexpected inline Exec* property {p} on {} ({line})",
                            act.name
                        );
                    }
                }
                match act.placement {
                    ActPlacement::InsideUnitView => {
                        assert!(
                            props.contains(&"--property=TemporaryFileSystem=/:ro"),
                            "{} must run inside the empty-root mount view",
                            act.name
                        );
                        assert!(
                            !cmd.iter()
                                .any(|w| w.contains(&unit_journal.display().to_string())),
                            "inside-view command must never depend on recorder dir: {cmd:?}"
                        );
                    }
                    ActPlacement::OutsideUnitView => {
                        assert!(
                            !props
                                .iter()
                                .any(|p| p.starts_with("--property=TemporaryFileSystem=")
                                    || p.starts_with("--property=BindPaths=")
                                    || p.starts_with("--property=BindReadOnlyPaths=")
                                    || p.starts_with("--property=MountAPIVFS=")
                                    || p.starts_with("--uid=")
                                    || p.starts_with("--slice=")),
                            "outside-view host act {} must carry no job-view walls: {line}",
                            act.name
                        );
                    }
                }
            }
            let expected: std::collections::BTreeSet<&str> =
                UNIT_ACTS.iter().map(|a| a.unit_suffix).collect();
            assert_eq!(
                matched_suffixes, expected,
                "every act in UNIT_ACTS must be armed (and nothing unlisted)"
            );
        }
    }

    #[test]
    fn the_card_proof_judges_each_units_release_record_and_its_host_acts() {
        let script_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../hosts/home/tests/train_order_on_a_card.sh");
        let script = fs::read_to_string(&script_path)
            .unwrap_or_else(|e| panic!("read {}: {e}", script_path.display()));

        let extract = |marker: &str| -> String {
            let start = script
                .find(marker)
                .unwrap_or_else(|| panic!("missing {marker}"));
            let body = &script[start + marker.len()..];
            let end = body.find("\nPY\n").expect("missing closing PY heredoc");
            body[..end].to_string()
        };
        let talk_py = extract("cat > \"$T/talk.py\" <<'PY'\n");

        // Verify the script cleans up the new recorder units and calls the host-act/release judge
        // for BOTH the card unit and the plain unit.
        assert!(
            script.contains("$unit-record-ok.path")
                && script.contains("$unit-record-fail.path")
                && script.contains("$unit-record-ok.service")
                && script.contains("$unit-record-fail.service"),
            "clean() must stop and reset the separate host recorder units"
        );
        assert!(
            talk_py.matches("judge_unit_host_acts_and_release(").count() >= 3,
            "talk.py must define and call judge_unit_host_acts_and_release for both card and plain units"
        );

        let tmp = tempfile::tempdir().unwrap();
        let talk_file = tmp.path().join("talk.py");
        fs::write(&talk_file, &talk_py).unwrap();

        let py_check = r#"
import importlib.util, os, py_compile, sys
from pathlib import Path

talk_file, work = sys.argv[1:]
py_compile.compile(talk_file, doraise=True)

spec = importlib.util.spec_from_file_location("talk", talk_file)
talk = importlib.util.module_from_spec(spec)
spec.loader.exec_module(talk)

def hex66(byte_hex):
    return "01" + (byte_hex * 16) + ("00" * 16)

def setup_case(base_dir, name, key_hex, end_release, recorded_line):
    d = Path(base_dir) / name
    d.mkdir(parents=True, exist_ok=True)
    unit = f"oneiron-job-{key_hex}"
    if end_release is not None:
        (d / f"{key_hex}.end").write_text(
            f"oneiron-job-end 1\nkey {key_hex}\nunit {unit.encode().hex()}\n"
            f"start 1000\nempty 2000\ncause exited\nexit 0\nrelease {end_release}\n"
        )
    if recorded_line is not None:
        (d / f"{unit}.release").write_text(
            f"{recorded_line}\nresult success\ncode exited\nstatus 0\nrecorded_ms 2001\n"
        )
    return unit, d

for label, key_hex, inv in [
    ("card", "01" + "aa" * 32, "1a" * 16),
    ("plain", "01" + "bb" * 32, "2b" * 16),
]:
    rel = "01" + inv + "0" * 32
    whose = f"the unit ({label})"

    def healthy_show(unit_name, props):
        if unit_name == f"oneiron-job-{key_hex}.service":
            return {
                "LoadState": "loaded",
                "ActiveState": "inactive",
                "Result": "success",
                "ExecMainCode": "1",
                "ExecMainStatus": "0",
                "ExecStopPost": "",
                "InvocationID": inv,
            }
        if unit_name == f"oneiron-job-{key_hex}-record-ok.service":
            return {
                "LoadState": "loaded",
                "ActiveState": "inactive",
                "Result": "success",
                "ExecMainCode": "1",
                "ExecMainStatus": "0",
            }
        if unit_name in (
            f"oneiron-job-{key_hex}-record-fail.service",
            f"oneiron-job-{key_hex}-cutoff.service",
        ):
            return {
                "LoadState": "loaded",
                "ActiveState": "inactive",
                "Result": "success",
                "ExecMainCode": "0",
                "ExecMainStatus": "0",
            }
        return None

    # 1. Healthy unit: recorder exited 0, other host acts clean, .release matches .end -> passes.
    unit, d = setup_case(work, f"{label}-ok", key_hex, rel, rel)
    info, fails = talk.judge_unit_host_acts_and_release(unit, d, whose, show_fn=healthy_show)
    assert fails == [], f"{label} healthy case failed: {fails} ({info})"
    assert info["ok"] is True

    # 2. Exact 25 Dec 11:56 failure: ExecStopPost exited 226/NAMESPACE, Result=exit-code, no .release,
    #    no host recorder unit loaded -> fails on every count.
    unit, d = setup_case(work, f"{label}-226-old", key_hex, rel, None)
    def old_226_show(unit_name, props):
        if unit_name == f"{unit}.service":
            return {
                "LoadState": "loaded",
                "ActiveState": "failed",
                "Result": "exit-code",
                "ExecMainCode": "1",
                "ExecMainStatus": "0",
                "ExecStopPost": "{ path=/bin/sh ; argv[]=/bin/sh /tmp/u.record.sh ; code=exited ; status=226/NAMESPACE }",
                "InvocationID": inv,
            }
        return {"LoadState": "not-found", "ActiveState": "inactive", "Result": "", "ExecMainCode": "0", "ExecMainStatus": "0"}
    info, fails = talk.judge_unit_host_acts_and_release(unit, d, whose, show_fn=old_226_show)
    assert fails and info["ok"] is False, f"{label} old 226/NAMESPACE must fail"
    assert any("226" in f or "ExecStopPost" in f for f in fails), fails
    assert any(".release" in f for f in fails), fails

    # 3. Dead recorder unit (exited 226 or 1), even if a .release file happened to exist -> fails.
    unit, d = setup_case(work, f"{label}-dead-rec", key_hex, rel, rel)
    def dead_rec_show(unit_name, props):
        res = healthy_show(unit_name, props)
        if unit_name == f"{unit}-record-ok.service":
            res = {
                "LoadState": "loaded",
                "ActiveState": "failed",
                "Result": "exit-code",
                "ExecMainCode": "1",
                "ExecMainStatus": "226",
            }
        return res
    info, fails = talk.judge_unit_host_acts_and_release(unit, d, whose, show_fn=dead_rec_show)
    assert fails and info["ok"] is False, f"{label} dead recorder must fail"

    # 4. CONDITION NOT READ: recorder whose exit is unknown counts as dead (show returns None, or
    #    not-found, or ExecMainCode=0 never ran).
    for why, bad_rec in [
        ("show-none", None),
        ("not-found", {"LoadState": "not-found", "ActiveState": "inactive", "Result": "success", "ExecMainCode": "0", "ExecMainStatus": "0"}),
        ("never-ran", {"LoadState": "loaded", "ActiveState": "inactive", "Result": "success", "ExecMainCode": "0", "ExecMainStatus": "0"}),
        ("missing-status", {"LoadState": "loaded", "ActiveState": "inactive", "Result": "success", "ExecMainCode": "1", "ExecMainStatus": ""}),
    ]:
        unit, d = setup_case(work, f"{label}-unknown-{why}", key_hex, rel, rel)
        def unknown_show(unit_name, props, _bad=bad_rec):
            if unit_name == f"{unit}-record-ok.service":
                return _bad
            return healthy_show(unit_name, props)
        info, fails = talk.judge_unit_host_acts_and_release(unit, d, whose, show_fn=unknown_show)
        assert fails and info["ok"] is False, f"{label} unknown recorder ({why}) must count as dead"

    # 5. Missing .release (even when recorder claims exit 0) -> fails.
    unit, d = setup_case(work, f"{label}-missing-rel", key_hex, rel, None)
    info, fails = talk.judge_unit_host_acts_and_release(unit, d, whose, show_fn=healthy_show)
    assert fails and info["ok"] is False, f"{label} missing .release must fail"

    # 6. Malformed .release first line (not 66 lowercase hex) -> fails.
    for tag, bad_line in [("upper", rel.upper()), ("short", "01abcd"), ("empty", "")]:
        unit, d = setup_case(work, f"{label}-bad-rel-{tag}", key_hex, rel, bad_line)
        info, fails = talk.judge_unit_host_acts_and_release(unit, d, whose, show_fn=healthy_show)
        assert fails and info["ok"] is False, f"{label} malformed .release ({tag}) must fail"

    # 7. Wrong .release id (valid 66 lowercase hex, differs from .end) -> fails.
    wrong_rel = "01" + ("ff" * 16) + "0" * 32
    unit, d = setup_case(work, f"{label}-wrong-rel", key_hex, rel, wrong_rel)
    info, fails = talk.judge_unit_host_acts_and_release(unit, d, whose, show_fn=healthy_show)
    assert fails and info["ok"] is False, f"{label} mismatched .release id must fail"

    # 8. Failed cutoff host act -> fails.
    unit, d = setup_case(work, f"{label}-bad-cutoff", key_hex, rel, rel)
    def bad_cutoff_show(unit_name, props):
        res = healthy_show(unit_name, props)
        if unit_name == f"{unit}-cutoff.service":
            res = {
                "LoadState": "loaded",
                "ActiveState": "failed",
                "Result": "exit-code",
                "ExecMainCode": "1",
                "ExecMainStatus": "1",
            }
        return res
    info, fails = talk.judge_unit_host_acts_and_release(unit, d, whose, show_fn=bad_cutoff_show)
    assert fails and info["ok"] is False, f"{label} failed cutoff host act must fail"

    # 9. Missing .end record -> fails.
    unit, d = setup_case(work, f"{label}-missing-end", key_hex, None, rel)
    info, fails = talk.judge_unit_host_acts_and_release(unit, d, whose, show_fn=healthy_show)
    assert fails and info["ok"] is False, f"{label} missing .end must fail"

print("ok")
"#;

        let out = command_output(
            "python3",
            &[
                "-I",
                "-B",
                "-c",
                py_check,
                talk_file.to_str().unwrap(),
                tmp.path().to_str().unwrap(),
            ],
        );
        assert!(
            out.status.success(),
            "python host-acts/release proof check failed: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
