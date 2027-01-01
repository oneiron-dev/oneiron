use super::*;
use crate::{JobControl, SAID_BYTES};
use core_pack_api::{ContentHash, base::Purpose};
use std::cell::RefCell;
use std::os::unix::fs::symlink;

thread_local! {
    pub(super) static STAND_INS: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

// Another fork can inherit a writable script descriptor before exec (ETXTBSY).
pub(super) static STAND_IN_EXEC_LOCK: std::sync::RwLock<()> = std::sync::RwLock::new(());

// A host that holds only the slice. systemd 262 fails a grouped stop if *any*
// unit is absent. Keep each argument on its own line when recording binds.
const MANAGER: &str = r#"#!/bin/sh
dir=${0%/*}
program=${0##*/}
printf '%s %s\n' "$program" "$*" >> "$dir/log"
case "$program $1" in
    "systemd-run "*)
        printf '%s\n' "$@" > "$dir/${1#--unit=}.args"
        if test -f "$dir/refused"; then /bin/cat "$dir/refused" >&2; exit 1; fi ;;
    "systemctl stop")
        if test "$#" != 2; then exit 5; fi
        case "$2" in *.slice) echo "stopped $2" >> "$dir/log";; *) exit 5;; esac ;;
    "systemctl show")
        echo LoadState=loaded
        case "$2" in
            *-record-*.service | *.slice) echo ActiveState=inactive ;;
            *.service) /bin/cat "$dir/state" ;;
            *) echo ActiveState=inactive ;;
        esac ;;
    "busctl get-property")
        case "$5" in
            Job) /bin/cat "$dir/job" ;;
            InactiveEnterTimestamp) echo t 9000 ;;
            InactiveExitTimestamp)
                case "$3" in
                    *_2dcutoff_2eservice) /bin/cat "$dir/cutoff" ;;
                    *) echo t 1000 ;;
                esac ;;
        esac ;;
    "getent passwd") echo "$2:x:65534:65534:job:/:/usr/bin/nologin" ;;
esac
"#;

struct Host {
    dir: tempfile::TempDir,
    request: Request,
    linux: Linux,
    journal: PathBuf,
    prerequisite: Option<PathBuf>,
}

impl Drop for Host {
    fn drop(&mut self) {
        STAND_INS.set(None);
    }
}

impl Host {
    fn new(device: Option<&str>) -> Self {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let root = dir.path().canonicalize().unwrap();
        {
            let _write = STAND_IN_EXEC_LOCK.write().unwrap();
            let manager = root.join("manager");
            fs::write(&manager, MANAGER).unwrap();
            fs::set_permissions(&manager, fs::Permissions::from_mode(0o700)).unwrap();
            for name in ["systemctl", "busctl", "getent", "systemd-run"] {
                fs::hard_link(&manager, root.join(name)).unwrap();
            }
        }
        fs::write(root.join("state"), "ActiveState=inactive").unwrap();
        fs::write(root.join("job"), r#"(uo) 0 "/""#).unwrap();
        fs::write(root.join("cutoff"), "t 0").unwrap();
        let mirror = root.join("mirror");
        fs::create_dir_all(mirror.join("bin")).unwrap();
        fs::write(mirror.join("bin/job"), b"job").unwrap();
        fs::write(mirror.join("input"), b"input").unwrap();
        let scratch = root.join("scratch_2.d");
        fs::DirBuilder::new().mode(0o700).create(&scratch).unwrap();
        let request = Request {
            key: Id::of(
                Purpose::new("test.host.job.unit.linux"),
                &[root.as_os_str().as_encoded_bytes()],
            ),
            mirror,
            entry: "bin/job".into(),
            pin: ContentHash::of(b"job"),
            args: vec!["--once".into(), "private words".into()],
            inputs: vec![("input".into(), ContentHash::of(b"input"))],
            scratch,
            outputs: vec![],
            account: "job".into(),
            bounds: Bounds {
                memory_bytes: 1 << 20,
                tasks: 8,
                disk_bytes: 1 << 21,
                device: device.map(String::from),
                maximum_ms: 120_000,
                grace_ms: 2000,
            },
        };
        assert!(STAND_INS.replace(Some(root.clone())).is_none());
        Self {
            dir,
            request,
            linux: Linux::new(),
            journal: root.join("journal"),
            prerequisite: None,
        }
    }

    fn control(&self) -> JobControl {
        JobControl::open(&self.journal).unwrap()
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.dir.path().join(name), text).unwrap();
    }

    fn log(&self) -> String {
        fs::read_to_string(self.dir.path().join("log")).unwrap()
    }

    fn args(&self, name: &str) -> Vec<String> {
        fs::read_to_string(self.dir.path().join(format!("{name}.args")))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn refused(&self, reason: &str, attempts: usize) -> Failed {
        let now = Moment(now_ms().unwrap());
        let Err(Error::Failed(failed)) = self.control().launch(&self.request, now, self) else {
            panic!("expected refusal for {reason}")
        };
        assert!(failed.stderr.contains(reason), "{failed}");
        assert!(failed.to_string().contains(reason), "{failed}");
        let reopened = self.control();
        let key = self.request.key;
        let end = reopened.end(key).unwrap().unwrap();
        assert_eq!(
            (end.cause, end.start, end.empty, end.exit),
            (Cause::Failed, now, now, None)
        );
        assert_eq!(reopened.failed(key).unwrap().unwrap(), failed.to_string());
        let log = self.log();
        assert!(!log.contains("systemctl start "), "{log}");
        assert_eq!(
            log.matches("systemd-run --unit=").count(),
            attempts,
            "{log}"
        );
        if self.prerequisite.is_none() {
            let made = log.find("StartTransientUnit").unwrap();
            let stopped = log.find(&format!("stopped {}.slice\n", end.unit)).unwrap();
            assert!(made < stopped, "{log}");
        } else {
            assert!(!log.contains("StartTransientUnit"), "{log}");
        }
        failed
    }
}

// Replace only the privileged account and filesystem handoff. Everything
// from the slice to the manager's final observation uses the Linux backend.
impl Backend for Host {
    fn isolate(&self, plan: &Plan) -> Result<(), Error> {
        check_bindable(&self.prerequisite).map_err(Error::Failed)?;
        slice(plan)
    }

    fn arm(&self, plan: &Plan, recorder: &Path) -> Result<(), Error> {
        self.linux.arm(plan, recorder)
    }
    fn exec(&self, plan: &Plan) -> Result<(), Error> {
        self.linux.exec(plan)
    }
    fn observe(&self, plan: &Plan) -> Result<Observation, Error> {
        self.linux.observe(plan)
    }
    fn stop(&self, plan: &Plan) -> Result<(), Error> {
        self.linux.stop(plan)
    }
    fn disarm(&self, plan: &Plan) -> Result<(), Error> {
        self.linux.disarm(plan)
    }
}

const BASE: &[&str] = &[
    "/usr",
    "/bin",
    "/sbin",
    "/lib",
    "/lib64",
    "/etc/ld.so.cache",
    "/etc/localtime",
    "/etc/nsswitch.conf",
];

const NVIDIA0: &[&str] = &["/dev/nvidia0 rw", "/dev/nvidiactl rw", "/dev/nvidia-uvm rw"];
const NVIDIA1: &[&str] = &["/dev/nvidia1 rw", "/dev/nvidiactl rw", "/dev/nvidia-uvm rw"];

// Validate every property, including repeated binds, without fixing the order
// of unrelated settings. Unknown settings must not widen the job's view.
fn check_job(
    host: &Host,
    plan: &Plan,
    args: &[String],
    stop_ms: u64,
    devices: &[&str],
    owner: Option<&Path>,
    cache: Option<&Path>,
) {
    let request = &plan.request;
    let scratch = request.scratch.to_str().unwrap();
    let unit = &plan.unit;
    let split = args.iter().position(|a| a == "--").unwrap();
    let entry = request.mirror.join(&request.entry);
    assert_eq!(
        args[split + 1..],
        [entry.to_str().unwrap(), "--once", "private words"]
    );
    let dir = host.journal.display();
    let flags = [
        format!("--unit={unit}"),
        format!("--slice={unit}.slice"),
        "--uid=job".into(),
        format!("--working-directory={scratch}"),
        format!("--path-property=PathExists={dir}/{unit}.exec"),
        "--service-type=exec".into(),
        "--expand-environment=no".into(),
    ];
    assert_eq!(args[..flags.len()], flags);
    let mut properties = std::collections::BTreeMap::<_, Vec<_>>::new();
    for arg in &args[flags.len()..split] {
        let (name, value) = arg
            .strip_prefix("--property=")
            .unwrap()
            .split_once('=')
            .unwrap();
        properties.entry(name).or_default().push(value);
    }
    let mut check = |name: &str, expected: &[&str]| {
        assert_eq!(
            properties.remove(name).unwrap_or_default(),
            expected,
            "{name}"
        );
    };
    let card = !devices.is_empty();
    let shm = if card {
        "/dev/shm:mode=1777,nosuid,nodev"
    } else {
        "/dev/shm:ro"
    };
    check(
        "TemporaryFileSystem",
        &["/:ro", "/run:ro", "/var/run:ro", shm],
    );
    check("BindPaths", &[scratch]);
    let input = request.mirror.join("input");
    let mut reads = BASE.to_vec();
    if let Some(read) = owner {
        reads.push(read.to_str().unwrap());
    }
    reads.extend([entry.to_str().unwrap(), input.to_str().unwrap()]);
    check("BindReadOnlyPaths", &reads);
    if let Some(path) = cache {
        check(
            "Environment",
            &[&format!("CUDA_CACHE_PATH={}", path.display())],
        );
    }
    check("DeviceAllow", devices);
    if card {
        check("DevicePolicy", &["closed"]);
        check("InaccessiblePaths", &["-/dev/log"]);
    } else {
        check("PrivateDevices", &["yes"]);
    }
    for (name, value) in [
        ("MountAPIVFS", "yes"),
        ("BindLogSockets", "no"),
        ("ProtectProc", "invisible"),
        ("ProtectKernelTunables", "yes"),
        ("ProtectKernelModules", "yes"),
        ("ProtectControlGroups", "yes"),
        ("PrivateIPC", "yes"),
        ("PrivateNetwork", "yes"),
        ("RestrictAddressFamilies", if card { "AF_UNIX" } else { "" }),
        ("IPAddressDeny", "any"),
        ("NoNewPrivileges", "yes"),
        ("RestrictSUIDSGID", "yes"),
        ("CapabilityBoundingSet", ""),
        ("UMask", "0077"),
        ("ExitType", "cgroup"),
        ("KillMode", "control-group"),
        ("KillSignal", "SIGTERM"),
        ("SendSIGKILL", "yes"),
        ("MemoryMax", "1048576"),
        ("MemorySwapMax", "0"),
        ("TasksMax", "8"),
        ("LimitFSIZE", "2097152"),
        ("TimeoutStopSec", &format!("{stop_ms}ms")),
        ("OnSuccess", &format!("{unit}-record-ok.service")),
        ("OnFailure", &format!("{unit}-record-fail.service")),
    ] {
        check(name, &[value]);
    }
    assert!(
        properties.is_empty(),
        "unexpected properties: {properties:?}"
    );
}

#[test]
fn only_named_paths_and_devices_reach_the_job() {
    assert_eq!(
        MACHINE_BASE.iter().map(|e| e.path).collect::<Vec<_>>(),
        BASE
    );
    assert!(MACHINE_BASE.iter().all(|e| !e.needed_by.trim().is_empty()));
    // The MIR proof covers the arithmetic. Check the manager receives both
    // values in milliseconds at each transition, including the capped margin.
    for ((grace, margin, timeout), device, nodes, owner) in [
        ((1, 0, 1), None, &[][..], false),
        ((7, 0, 7), None, &[][..], true),
        ((8, 1, 5), Some("nvidia1"), NVIDIA1, true),
        ((100, 12, 64), Some("/dev/nvidia0"), NVIDIA0, false),
        ((2000, 50, 1850), Some("card-1"), &["/dev/card-1 rw"], false),
        (
            (9999, 50, 9849),
            Some("/dev/dri/card1"),
            &["/dev/dri/card1 rw"],
            true,
        ),
    ] {
        let mut host = Host::new(device);
        host.request.bounds.grace_ms = grace;
        let read = host.dir.path().join("owner");
        fs::create_dir(&read).unwrap();
        let shared = host.linux.clone();
        assert!(shared.owner_readable().is_empty());
        if owner {
            shared.set_owner_readable(vec![read.clone(), read.join(".")]);
            assert_eq!(host.linux.owner_readable().len(), 2);
        }
        let now = Moment(now_ms().unwrap());
        let plan = host.control().launch(&host.request, now, &host).unwrap();
        let after = now_ms().unwrap();
        let unit = &plan.unit;
        check_job(
            &host,
            &plan,
            &host.args(unit),
            timeout,
            nodes,
            owner.then_some(read.as_path()),
            None,
        );
        let policy = "MemoryMax t 1048576 MemorySwapMax t 0 TasksMax t 8 DevicePolicy s closed";
        let policy = if nodes.is_empty() {
            format!("4 {policy} 0")
        } else {
            format!(
                "5 {policy} DeviceAllow a(ss) {} {} 0",
                nodes.len(),
                nodes.join(" ")
            )
        };
        let log = host.log();
        assert!(
            log.contains(&format!(" {unit}.slice fail {policy}\n")),
            "{log}"
        );
        assert!(log.ends_with(&format!("systemctl start {unit}.service\n")));
        let launches = log.lines().filter_map(|l| {
            l.strip_prefix("systemd-run --unit=")?
                .split_ascii_whitespace()
                .next()
        });
        assert_eq!(
            launches.collect::<Vec<_>>(),
            ["", "-record-ok", "-record-fail", "-cutoff"].map(|s| format!("{unit}{s}"))
        );

        check_host_acts(&host, &plan, after, margin);
        host.disarm(&plan).unwrap();
        let log = host.log();
        let stopped: Vec<_> = log
            .lines()
            .filter_map(|l| l.strip_prefix("systemctl stop "))
            .collect();
        let expected = [
            ".path",
            "-cutoff.timer",
            "-record-ok.path",
            "-record-fail.path",
            ".service",
            "-record-ok.service",
            "-record-fail.service",
            ".slice",
        ];
        assert_eq!(stopped, expected.map(|suffix| format!("{unit}{suffix}")));
        shared.set_owner_readable(vec![]);
        assert!(host.linux.owner_readable().is_empty());
    }
}

fn check_host_acts(host: &Host, plan: &Plan, after: u64, margin: u64) {
    let unit = &plan.unit;
    let dir = host.journal.to_str().unwrap();
    for (suffix, script) in [
        ("record-ok", "record"),
        ("record-fail", "record"),
        ("cutoff", "cutoff"),
    ] {
        let name = format!("{unit}-{suffix}");
        let args = host.args(&name);
        assert_eq!(args[0], format!("--unit={name}"));
        let at = if script == "cutoff" {
            let delay: u64 = args[1]
                .strip_prefix("--on-active=")
                .unwrap()
                .strip_suffix("ms")
                .unwrap()
                .parse()
                .unwrap();
            let due = plan.term.0 - margin;
            assert!((plan.start.0..=after).contains(&(due - delay)));
            assert_eq!(args[2], "--timer-property=AccuracySec=1us");
            3
        } else {
            assert_eq!(
                args[1],
                format!("--path-property=PathExists={dir}/{unit}.{suffix}.exec")
            );
            2
        };
        let executable = format!("{dir}/{unit}.{script}.sh");
        assert!(Path::new(&executable).is_file());
        assert_eq!(
            args[at..],
            [
                "--property=Type=oneshot",
                "--expand-environment=no",
                "--",
                "/bin/sh",
                &executable,
                dir,
                unit
            ]
        );
    }
}

#[test]
fn refusal_never_retries_without_the_wall_or_leaks_program_words() {
    const REFUSED: &str =
        "Failed to start transient path unit: Failed to set unit properties: Invalid argument";
    for (device, families) in [(None, ""), (Some("nvidia1"), "AF_UNIX")] {
        let host = Host::new(device);
        host.write("refused", REFUSED);
        let failed = host.refused(REFUSED, 1);
        assert_eq!(failed.status, Some(1));
        assert_eq!(failed.stderr, REFUSED);
        assert!(
            failed
                .to_string()
                .ends_with(&format!("exited with 1: {REFUSED}"))
        );
        assert!(
            failed
                .command
                .starts_with("systemd-run --unit=oneiron-job-")
        );
        for property in [
            format!("RestrictAddressFamilies={families}"),
            "TemporaryFileSystem=/run:ro".into(),
            "TemporaryFileSystem=/var/run:ro".into(),
        ] {
            assert!(
                failed.command.contains(&format!(" --property={property} ")),
                "{failed}"
            );
        }
        for word in &host.request.args {
            assert!(!failed.command.contains(word), "{failed}");
        }
    }
    let host = Host::new(None);
    let prefix = "x".repeat(SAID_BYTES - 1);
    host.write(
        "refused",
        &format!("{prefix}🦀{}", "y".repeat(3 * SAID_BYTES)),
    );
    let failed = host.refused(&prefix, 1);
    assert_eq!(
        failed.stderr,
        format!("{prefix} ... ({} bytes more)", 4 + 3 * SAID_BYTES)
    );
}

#[test]
fn unbindable_paths_are_named_at_the_stage_that_refused_them() {
    for (device, base) in [
        (None, "/etc/ld.so.cache"),
        (Some("nvidia1"), "/etc/localtime"),
    ] {
        for owner in [false, true] {
            let host = Host::new(device);
            let path = if owner {
                let path = host.dir.path().join("owner");
                fs::create_dir(&path).unwrap();
                host.linux.set_owner_readable(vec![path.clone()]);
                path
            } else {
                PathBuf::from(base)
            };
            let path = path.to_str().unwrap();
            host.write(
                "refused",
                &format!("Failed to mount {path}: No such file or directory"),
            );
            host.refused(path, 1);
            assert!(
                host.log()
                    .contains(&format!(" --property=BindReadOnlyPaths={path} "))
            );
        }
        let host = Host::new(device);
        let missing = host.dir.path().join("missing");
        host.linux.set_owner_readable(vec![missing.clone()]);
        host.refused(missing.to_str().unwrap(), 0);
    }
    for candidate in [
        "relative/folder",
        "/",
        "/opt/../etc",
        "/bad:colon",
        "/path with space",
        "journal",
        "parent",
        "alias",
    ] {
        let host = Host::new(None);
        let path = match candidate {
            "journal" => host.journal.clone(),
            "parent" => host.journal.parent().unwrap().to_owned(),
            "alias" => {
                let alias = host.dir.path().join("alias");
                symlink(&host.journal, &alias).unwrap();
                alias
            }
            other => other.into(),
        };
        host.linux.set_owner_readable(vec![path.clone()]);
        let failed = host.refused(path.to_str().unwrap(), 0);
        assert_eq!(failed.command, format!("bind {}", path.display()));
    }
    let mut host = Host::new(None);
    let absent = host.dir.path().join("moved-after-upgrade/lib.so");
    host.prerequisite = Some(absent.clone());
    let failed = host.refused(absent.to_str().unwrap(), 0);
    assert_eq!(failed.command, format!("bind {}", absent.display()));
}

#[test]
fn release_is_the_first_monitor_invocation_and_waits_for_its_recorder() {
    let host = Host::new(None);
    let plan = host
        .control()
        .launch(&host.request, Moment(now_ms().unwrap()), &host)
        .unwrap();
    let unit = &plan.unit;
    let inv = "0123456789abcdef0123456789abcdef";
    let run = |monitor: Option<&str>, result: &str| {
        let mut cmd = Command::new("/bin/sh");
        cmd.arg(host.journal.join(format!("{unit}.record.sh")))
            .arg(&host.journal)
            .arg(unit)
            .env("INVOCATION_ID", "fedcba9876543210fedcba9876543210")
            .env_remove("MONITOR_INVOCATION_ID")
            .env("MONITOR_SERVICE_RESULT", result)
            .env("MONITOR_EXIT_CODE", "exited")
            .env("MONITOR_EXIT_STATUS", "0");
        if let Some(id) = monitor {
            cmd.env("MONITOR_INVOCATION_ID", id);
        }
        let _read = STAND_IN_EXEC_LOCK.read().unwrap();
        cmd.output().unwrap().status.success()
    };
    let files = || fs::read_dir(&host.journal).unwrap().count();
    let before = files();
    assert!(!run(None, "success"));
    assert_eq!(files(), before);
    assert!(run(Some(inv), "timeout"));
    assert!(run(Some("abcdabcdabcdabcdabcdabcdabcdabcd"), "success"));
    assert_eq!(files(), before + 1);
    let release = fs::read_to_string(host.journal.join(format!("{unit}.release"))).unwrap();
    let expected = format!("01{inv}{}", "0".repeat(32));
    assert!(release.starts_with(&format!(
        "{expected}\nresult timeout\ncode exited\nstatus 0\nrecorded_ms "
    )));

    let state = |id: &str, status: &str, result: &str, code: i32| {
        host.write("state",
        &format!("ActiveState={status}\nResult={result}\nExecMainCode={code}\nExecMainStatus=0\nInvocationID={id}"))
    };
    for invalid in ["0123", &inv.to_uppercase()] {
        state(invalid, "inactive", "success", 1);
        assert_eq!(host.observe(&plan), Err(Error::Unknown));
    }
    state(inv, "active", "success", 1);
    assert_eq!(host.observe(&plan), Ok(Observation::Live));
    state(inv, "inactive", "success", 1);
    host.write("job", r#"(uo) 42 "/org/freedesktop/systemd1/job/42""#);
    assert_eq!(host.observe(&plan), Ok(Observation::Live));
    host.write("job", "t 123");
    assert_eq!(host.observe(&plan), Err(Error::Unknown));
    host.write("job", r#"(uo) 0 "/""#);
    for (cutoff, status, result, exit, cause) in [
        (5, "failed", "timeout", Some(0), Cause::Cutoff),
        (9, "inactive", "success", Some(0), Cause::Cutoff),
        (10, "inactive", "success", Some(0), Cause::Exited),
        (0, "inactive", "success", None, Cause::Stopped),
        (0, "failed", "signal", None, Cause::Exited),
    ] {
        host.write("cutoff", &format!("t {cutoff}000"));
        state(inv, status, result, if exit.is_some() { 1 } else { 2 });
        let Observation::Empty(end) = host.observe(&plan).unwrap() else {
            panic!("missing end for {result}")
        };
        assert_eq!((end.cause, end.exit, end.empty), (cause, exit, Moment(9)));
        assert_eq!(end.release.to_hex(), expected);
    }
    let log = host.log();
    let name = format!("oneiron_2djob_2d{}", host.request.key.to_hex());
    for suffix in ["", "_2drecord_2dok", "_2drecord_2dfail", "_2dcutoff"] {
        assert!(log.contains(&format!(
            "/org/freedesktop/systemd1/unit/{name}{suffix}_2eservice "
        )));
    }
}

// Filesystem boundary just before and after the privileged ownership handoff.
// Keep real metadata and bind generation, with the unit uid supplied locally.
#[test]
fn compiled_kernels_stay_private_to_their_order() {
    let host = Host::new(Some("nvidia0"));
    let mut inodes = Vec::new();
    for label in ["a", "b"] {
        let mut request = host.request.clone();
        request.key = Id::of(
            Purpose::new("test.host.job.unit.order"),
            &[label.as_bytes()],
        );
        let scratch = request.scratch.join(label);
        fs::DirBuilder::new().mode(0o700).create(&scratch).unwrap();
        request.scratch = scratch.clone();
        let uid = fs::metadata(&scratch).unwrap().uid();
        let path = scratch.join("cuda-cache");
        assert_eq!(KernelCache::verified(&request, uid, uid), KernelCache::None);
        let cache = KernelCache::prepare(&request, uid, uid);
        assert_eq!(cache, KernelCache::InScratch(path.clone()));
        let meta = fs::symlink_metadata(&path).unwrap();
        assert!(meta.is_dir());
        assert_eq!((meta.uid(), meta.mode() & 0o7777), (uid, 0o700));
        assert_eq!(
            path.canonicalize().unwrap(),
            scratch.canonicalize().unwrap().join("cuda-cache")
        );
        inodes.push((meta.dev(), meta.ino()));
        let compiled = path.join("kernel.cubin");
        fs::write(&compiled, label).unwrap();
        assert_eq!(KernelCache::prepare(&request, uid, uid), cache);
        assert_eq!(fs::read_to_string(compiled).unwrap(), label);
        let plan = host.control().plan(&request, Moment(0)).unwrap();
        let stop = timing::stop(request.bounds.grace_ms);
        let service = |cache| held_service(&plan, &host.journal, stop.timeout_ms, cache, &[]);
        check_job(
            &host,
            &plan,
            &service(&cache),
            1850,
            NVIDIA0,
            None,
            Some(&path),
        );
        check_job(
            &host,
            &plan,
            &service(&KernelCache::None),
            1850,
            NVIDIA0,
            None,
            None,
        );

        let foreign = if uid == 65534 { 1 } else { 65534 };
        assert_eq!(
            KernelCache::verified(&request, uid, foreign),
            KernelCache::None
        );
        assert_eq!(
            KernelCache::prepare(&request, foreign, foreign),
            KernelCache::None
        );
        request.bounds.device = None;
        rejected_cache(&request, uid);
    }
    assert_ne!(inodes[0], inodes[1]);
}

fn rejected_cache(request: &Request, uid: u32) {
    assert_eq!(
        KernelCache::prepare(request, uid, uid),
        KernelCache::None,
        "{request:?}"
    );
    assert_eq!(
        KernelCache::verified(request, uid, uid),
        KernelCache::None,
        "{request:?}"
    );
}

#[test]
fn a_cache_cannot_adopt_a_link_bad_mode_foreign_file_or_declared_output() {
    let mut host = Host::new(None);
    let request = &mut host.request;
    let scratch = request.scratch.clone();
    let uid = fs::metadata(&scratch).unwrap().uid();
    let cache = scratch.join("cuda-cache");
    rejected_cache(request, uid);
    request.bounds.device = Some("nvidia1".into());
    for output in ["cuda-cache", "cuda-cache/file"] {
        request.outputs = vec![output.into()];
        rejected_cache(request, uid);
    }
    request.outputs.clear();
    assert!(!cache.exists());
    let mode =
        |path: &Path, bits| fs::set_permissions(path, fs::Permissions::from_mode(bits)).unwrap();
    if uid != 0 {
        mode(&scratch, 0o500);
        rejected_cache(request, uid);
        mode(&scratch, 0o700);
        let foreign = if uid == 65534 { 1 } else { 65534 };
        assert_eq!(
            KernelCache::prepare(request, uid, foreign),
            KernelCache::None
        );
        assert!(!cache.exists());
    }
    fs::write(&cache, "existing file").unwrap();
    rejected_cache(request, uid);
    assert_eq!(fs::read_to_string(&cache).unwrap(), "existing file");
    fs::remove_file(&cache).unwrap();
    symlink(&request.mirror, &cache).unwrap();
    rejected_cache(request, uid);
    assert!(cache.is_symlink());
    fs::remove_file(&cache).unwrap();
    fs::create_dir(&cache).unwrap();
    for bad in [0o755, 0o770, 0o777, 0o500] {
        mode(&cache, bad);
        rejected_cache(request, uid);
        assert_eq!(fs::metadata(&cache).unwrap().mode() & 0o7777, bad);
    }
    mode(&cache, 0o700);
    mode(&scratch, 0o707);
    rejected_cache(request, uid);
    mode(&scratch, 0o700);
    let alias = host.dir.path().join("alias");
    symlink(&scratch, &alias).unwrap();
    for bad in [
        alias,
        scratch.join("cuda-cache/.."),
        "relative/scratch".into(),
        scratch.join("has space"),
        scratch.join("has:colon"),
    ] {
        request.scratch = bad;
        rejected_cache(request, uid);
    }
    request.scratch = scratch;
    let plan = host
        .control()
        .launch(&host.request, Moment(now_ms().unwrap()), &host)
        .unwrap();
    check_job(
        &host,
        &plan,
        &host.args(&plan.unit),
        1850,
        NVIDIA1,
        None,
        None,
    );
}
