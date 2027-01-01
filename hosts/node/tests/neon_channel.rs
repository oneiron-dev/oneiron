//! The native supervisor (`child::native`) with a real confined worker: only the pinned program starts, it sees nothing
//! of the host, frames and a read-only region reach it, and a budget or a revoke ends it whole at any moment.
#![cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::ContentHash;
use host_node::child::native::{
    INPUT_ENCODING_TEXT_JSON, NativeChildLease, NativeLaunchSpec, NativePins, NativeSupervisor,
};
use host_node::child::{
    CHILD_BUILD_NOT_PINNED, CHILD_NOT_STARTED, CHILD_OUT_OF_BUDGET, CHILD_REVOKED, ChildBudget,
    PinnedBuild,
};
use proofs_host::program::{said, script, wait_for};
use std::fs::{self, File};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

const BUDGET: Name = Name::new("test.native_channel.budget");
const WAIT: Duration = Duration::from_secs(10);

fn worker() -> &'static [u8] {
    static WORKER: OnceLock<Vec<u8>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("worker");
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/neon/worker.rs");
        let mut rustc = Command::new(Path::new(env!("CARGO")).with_file_name("rustc"));
        said(
            rustc
                .arg("--edition=2024")
                .arg(source)
                .arg("-o")
                .arg(&program)
                .output()
                .unwrap(),
        );
        fs::read(program).unwrap()
    })
}

/// A supervisor whose one pinned program is the worker, and the folder of its runs.
struct Rig {
    supervisor: NativeSupervisor,
    build: ContentHash,
    program: PathBuf,
    runs: tempfile::TempDir,
    _folder: tempfile::TempDir,
}

impl Rig {
    fn new() -> Rig {
        let folder = tempfile::tempdir_in("/tmp").unwrap();
        let program = script(folder.path(), "worker", "");
        fs::write(&program, worker()).unwrap();
        let build = ContentHash::of(worker());
        let supervisor = NativeSupervisor::new(vec![PinnedBuild {
            hash: build,
            program: program.clone(),
            args: vec![],
        }]);
        Rig {
            supervisor,
            build,
            program,
            runs: tempfile::tempdir_in("/tmp").unwrap(),
            _folder: folder,
        }
    }

    fn grant(&self) -> Id {
        Id::of(Purpose::new("test.native_channel"), &[b"grant"])
    }

    fn spec(&self, step: Duration) -> NativeLaunchSpec {
        let budget = ChildBudget {
            step,
            answer_bytes: 1024,
            frame_bytes: 1 << 16,
            memory_bytes: 2 << 30,
            processes: 64,
            descriptors: 128,
            setting: BUDGET,
        };
        NativeLaunchSpec {
            build: self.build,
            grant: self.grant(),
            budget,
            pages: 2,
            input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
            run_root: Some(self.runs.path().into()),
        }
    }

    fn observed(&self, model: &[u8]) -> NativePins {
        serde_json::from_slice(&self.supervisor.observe(&self.spec(WAIT), model).unwrap()).unwrap()
    }

    fn serve(&self, step: Duration, how: &str) -> Result<NativeChildLease, Name> {
        self.supervisor
            .serve(&self.spec(step), &self.observed(b""), how.as_bytes())
            .map_err(|refusal| refusal.word)
    }

    /// Nothing of a run is left: no process of it and no file.
    fn clean<const N: usize>(&self, pids: [u32; N]) {
        assert!(
            pids.iter()
                .all(|pid| !Path::new(&format!("/proc/{pid}")).exists())
        );
        assert_eq!(fs::read_dir(self.runs.path()).unwrap().count(), 0);
    }
}

fn pids(lease: &NativeChildLease) -> [u32; 2] {
    [lease.process_id(), lease.guest_id().unwrap()]
}

#[test]
fn observe_and_serve_under_linux_confinement_with_scm_rights_and_codec_v1() {
    let rig = Rig::new();
    let _open = File::open(&rig.program).unwrap();
    let model: Vec<u8> = (0..4099u32).map(|i| (i % 251) as u8).collect();
    let sum: u64 = model.iter().map(|b| u64::from(*b)).sum();
    let pins = rig.observed(&model);
    assert_eq!(
        (pins.model, &*pins.features),
        (format!("4099 bytes {sum}"), "env 0 files 0 network false")
    );

    let mut lease = rig.serve(WAIT, "echo").unwrap();
    let pids = pids(&lease);
    let of_guest = |name: &str| format!("/proc/{}/{name}", pids[1]);
    let status = fs::read_to_string(of_guest("status")).unwrap();
    assert!(
        status.contains("NoNewPrivs:\t1") && status.contains("Seccomp:\t2"),
        "{status}"
    );
    for space in ["ns/net", "ns/mnt", "ns/pid"] {
        assert_ne!(
            fs::read_link(of_guest(space)).unwrap(),
            fs::read_link(format!("/proc/self/{space}")).unwrap()
        );
    }
    let mode = |path: &Path| fs::symlink_metadata(path).unwrap().mode() & 0o777;
    assert_eq!(
        (mode(lease.run_dir()), mode(lease.socket_path())),
        (0o700, 0o600)
    );
    lease.send_frame(b"one").unwrap();
    assert_eq!(lease.recv_frame(WAIT).unwrap(), b"one");
    lease.send_frame_with_region(b"two", b"a region").unwrap();
    assert_eq!(lease.recv_frame(WAIT).unwrap(), b"two+a region");
    assert!(lease.reap().unwrap().success());
    rig.clean(pids);
}

#[test]
fn pin_verification_before_both_observe_and_serve_refuses_tampering_and_restores_cleanly() {
    let rig = Rig::new();
    let pins = rig.observed(b"");
    fs::write(&rig.program, [worker(), b"x"].concat()).unwrap();
    assert_eq!(
        rig.supervisor
            .observe(&rig.spec(WAIT), b"")
            .unwrap_err()
            .word,
        CHILD_BUILD_NOT_PINNED
    );
    let refused = rig
        .supervisor
        .serve(&rig.spec(WAIT), &pins, b"echo")
        .err()
        .unwrap();
    assert_eq!(refused.word, CHILD_BUILD_NOT_PINNED);
    rig.clean([]);
    fs::write(&rig.program, worker()).unwrap();
    let lease = rig.serve(WAIT, "echo").unwrap();
    let pids = pids(&lease);
    assert!(lease.reap().unwrap().success());
    rig.clean(pids);
    assert_eq!(fs::read(&rig.program).unwrap(), worker());
}

#[test]
fn socket_mode_budget_overflow_and_reap_timeout_are_enforced_with_cleanup() {
    let rig = Rig::new();
    let short = Duration::from_secs(1);
    for (how, step, why) in [
        ("open socket", WAIT, CHILD_NOT_STARTED),
        ("no socket", WAIT, CHILD_NOT_STARTED),
        ("never ready", short, CHILD_OUT_OF_BUDGET),
    ] {
        assert_eq!(rig.serve(step, how).err(), Some(why), "{how}");
        rig.clean([]);
    }
    let mut long = rig.serve(WAIT, "long answer").unwrap();
    let of_long = pids(&long);
    let refusal = long.recv_frame(WAIT).unwrap_err();
    assert!(
        refusal.word == CHILD_OUT_OF_BUDGET && refusal.why.contains(BUDGET.as_str()),
        "{refusal:?}"
    );
    rig.clean(of_long);
    let stays = rig.serve(short, "silent").unwrap();
    let of_stays = pids(&stays);
    assert_eq!(stays.reap().unwrap_err().word, CHILD_OUT_OF_BUDGET);
    rig.clean(of_stays);
}

/// Whether a thread, by its folder in `/proc`, waits in the kernel: what it called is under way.
fn waits(task: &Path) -> bool {
    let stat = fs::read_to_string(task.join("stat")).unwrap();
    stat.rsplit_once(") ").unwrap().1.starts_with('S')
}

/// A revoke wins over whatever is under way: a start, a read, a write into a full socket.
#[test]
fn concurrent_revoke_precedence_during_in_flight_recv_and_send() {
    let revoked = |rig: &Rig, act: &mut (dyn FnMut() -> Option<Name> + Send)| {
        let task = OnceLock::<PathBuf>::new();
        thread::scope(|scope| {
            let act = scope.spawn(|| {
                task.set(fs::canonicalize("/proc/thread-self").unwrap())
                    .unwrap();
                act()
            });
            // Two orders: the child is on the live list, which the revoke counts (a start lists it some time after it made
            // the run folder), and the act is under way, waiting on that child.
            wait_for("the act to wait on its live child", || {
                let live = rig.supervisor.live(&rig.grant()) == 1;
                let under_way = live && task.get().is_some_and(|task| waits(task));
                (under_way || act.is_finished()).then_some(())
            });
            assert!(!act.is_finished());
            let asked = Instant::now();
            assert_eq!(rig.supervisor.revoke(&rig.grant()), 1);
            assert_eq!(act.join().unwrap(), Some(CHILD_REVOKED));
            assert!(asked.elapsed() < Duration::from_secs(3));
        });
    };
    let rig = Rig::new();
    let pins = rig.observed(b"");
    revoked(&rig, &mut || {
        rig.supervisor
            .serve(&rig.spec(WAIT), &pins, b"never ready")
            .err()
            .map(|refusal| refusal.word)
    });
    let large = vec![0x42; 4 << 20];
    let acts: [fn(&mut NativeChildLease, &[u8]) -> Option<Name>; 3] = [
        |lease, _| lease.recv_frame(WAIT).err().map(|refusal| refusal.word),
        |lease, large| lease.send_frame(large).err().map(|refusal| refusal.word),
        |lease, large| {
            lease
                .send_frame_with_region(large, b"region")
                .err()
                .map(|refusal| refusal.word)
        },
    ];
    for act in acts {
        let rig = Rig::new();
        let mut lease = rig.serve(WAIT, "silent").unwrap();
        let pids = pids(&lease);
        revoked(&rig, &mut || act(&mut lease, &large));
        assert_eq!(lease.recv_frame(WAIT).unwrap_err().word, CHILD_REVOKED);
        rig.clean(pids);
    }
}
