//! The host's supervisor of processes (`host_node::child`), on this machine's own programs as pinned builds.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack::words::ORGAN_FRAME;
use core_pack::{OrganBuild, OrganRunner};
use core_pack_api::ContentHash;
use host_node::child::*;
use std::collections::BTreeSet;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const BUDGET_SETTING: Name = Name::new("test.child_step_budget");

fn pinned(program: &str, args: &[&str]) -> PinnedBuild {
    let bytes = std::fs::read(program).unwrap();
    let args = args.iter().map(|arg| arg.to_string()).collect();
    PinnedBuild {
        hash: ContentHash::of(&bytes),
        program: program.into(),
        args,
    }
}

fn organ(build: &PinnedBuild, step_ms: u64, answer_bytes: u64) -> ChildSpec {
    let budget = ChildBudget {
        step: Duration::from_millis(step_ms),
        answer_bytes,
        frame_bytes: 4096,
        memory_bytes: 1 << 30,
        processes: 64,
        descriptors: 64,
        setting: BUDGET_SETTING,
    };
    let grant = Id::of(Purpose::new("test.child"), &[]);
    ChildSpec {
        policy: ChildPolicy::Organ,
        build: build.hash,
        fence: PROCESS_FENCE,
        grant,
        budget,
    }
}

/// Ended and reaped.
fn gone(pid: u32) -> bool {
    !Path::new(&format!("/proc/{pid}")).exists()
}

/// What the handles of a process lead to, its first three apart.
fn handles(pid: &str) -> BTreeSet<PathBuf> {
    let handles = std::fs::read_dir(format!("/proc/{pid}/fd"))
        .unwrap()
        .flatten();
    let beyond =
        handles.filter(|handle| handle.file_name().to_str().unwrap().parse::<u32>().unwrap() > 2);
    beyond
        .filter_map(|handle| std::fs::read_link(handle.path()).ok())
        .collect()
}

/// A child is given no handle and no variable of the host's, its errors go nowhere and it stands in `/`; it ends with its
/// lease.
#[test]
fn the_child_inherits_no_handle_and_no_environment_of_the_host() {
    let cat = pinned("/bin/cat", &[]);
    let (_file, socket) = (
        std::fs::File::open("/bin/cat").unwrap(),
        TcpListener::bind("127.0.0.1:0").unwrap(),
    );
    let supervisor = Supervisor::new(vec![cat.clone()], vec![Fence::process()]);
    let mut lease = supervisor.start(&organ(&cat, 10_000, 1 << 20)).unwrap();
    assert_eq!(lease.step(b"ready").unwrap(), b"ready");
    let pid = lease.process_id();
    let hosts = handles("self");
    assert!(
        hosts.contains(Path::new("/bin/cat"))
            || hosts.contains(&std::fs::canonicalize("/bin/cat").unwrap())
    );
    assert!(handles(&pid.to_string()).is_disjoint(&hosts));
    let of = |name: &str| std::fs::read_link(format!("/proc/{pid}/{name}")).unwrap();
    assert_eq!((of("fd/2"), of("cwd")), ("/dev/null".into(), "/".into()));
    assert!(
        std::fs::read(format!("/proc/{pid}/environ"))
            .unwrap()
            .is_empty()
    );
    drop((socket, lease));
    assert!(gone(pid));
}

/// A step past its time, past its bytes or with no frame ends the child before the step answers, and names the Setting
/// that would let it through.
#[test]
fn a_step_past_its_time_or_its_bytes_ends_the_child() {
    let builds = [
        pinned("/bin/sleep", &["30"]),
        pinned("/bin/cat", &[]),
        pinned(
            "/bin/sh",
            &["-c", "printf '\\377\\377\\377\\377\\001'; exec sleep 30"],
        ),
    ];
    let supervisor = Supervisor::new(builds.to_vec(), vec![Fence::process()]);
    for (build, step_ms, bytes, word) in [
        (&builds[0], 200, 1 << 20, CHILD_OUT_OF_BUDGET),
        (&builds[1], 10_000, 1_000, CHILD_OUT_OF_BUDGET),
        (&builds[2], 10_000, 1 << 20, ORGAN_FRAME),
    ] {
        let mut lease = supervisor.start(&organ(build, step_ms, bytes)).unwrap();
        let (pid, began) = (lease.process_id(), Instant::now());
        let refusal = lease.step(&[7; 4_000]).unwrap_err();
        assert!(
            refusal.word == word && began.elapsed() < Duration::from_secs(5) && gone(pid),
            "{refusal:?}"
        );
        assert!(word != CHILD_OUT_OF_BUDGET || refusal.why.contains(BUDGET_SETTING.as_str()));
        assert_eq!(lease.step(b"again").unwrap_err().word, word);
    }
}

/// The organ port starts a build the host declared and hands over its lease; a revoke of the Grant ends it.
#[test]
fn the_organ_port_starts_a_declared_build_and_hands_over_its_lease() {
    let cat = pinned("/bin/cat", &[]);
    let supervisor = Supervisor::new(vec![cat.clone()], vec![Fence::process()]);
    let judged = organ(&cat, 10_000, 1 << 20);
    let starter = OrganStarter::new(&supervisor, PROCESS_FENCE, judged.grant, judged.budget);
    let platform = "x86_64-unknown-linux-gnu".to_owned();
    let unknown = OrganBuild {
        platform: platform.clone(),
        hash: ContentHash::of(b"no such build"),
        bytes: 0,
    };
    assert_eq!(
        starter.start(&unknown).err().unwrap().word,
        CHILD_BUILD_NOT_DECLARED
    );
    starter
        .start(&OrganBuild {
            platform,
            hash: cat.hash,
            bytes: 0,
        })
        .unwrap();
    let mut lease = starter.lease().unwrap();
    assert_eq!(lease.step(b"a request").unwrap(), b"a request");
    assert_eq!(supervisor.revoke(&judged.grant), 1);
    assert!(gone(lease.process_id()));
}

/// What a hostile script manages: to read, see and write files outside its folder, to reach a socket, to make sockets of
/// five families, to signal the host, to start more processes than its budget names and to take a GiB.
const HOSTILE: &str = r#"
import os, socket, sys, time
def tried(*moves):
    out = ''
    for move in moves:
        try:
            out += 'N' if move() is False else 'Y'
        except (OSError, MemoryError):
            out += 'N'
    return out
def forks():
    for i in range(32):
        if os.fork() == 0:
            time.sleep(60); os._exit(0)
S = socket
moves = [lambda: open(SECRET).read(), lambda: os.stat(SECRET), lambda: os.stat('/etc/passwd'),
    lambda: os.access('/etc/passwd', os.F_OK), lambda: open(SECRET + '.new', 'w'),
    lambda: S.create_connection(('127.0.0.1', PORT)), lambda: S.socket(S.AF_UNIX, S.SOCK_DGRAM), lambda: S.socketpair(),
    lambda: S.socket(S.AF_INET), lambda: S.socket(S.AF_INET6, S.SOCK_DGRAM), lambda: S.socket(16, S.SOCK_RAW, 0),
    lambda: os.kill(HOST, 0), forks, lambda: len(bytearray(1 << 30))]
n = int.from_bytes(sys.stdin.buffer.read(5)[:4], 'little')
tag = sys.stdin.buffer.read(n)[:16]
out = tag + tried(*moves).encode()
sys.stdout.buffer.write(len(out).to_bytes(4, 'little') + b'\0' + out)
sys.stdout.buffer.flush()
"#;

/// Behind the process fence the script manages every move; behind the Landlock fence, none. A machine whose kernel gives
/// Landlock 6 and user namespaces must prove the fence; on any other the test says so and proves nothing.
#[test]
fn a_child_behind_the_landlock_fence_reads_writes_and_reaches_nothing_outside_it() {
    let Some(fence) = Fence::landlock(&pinned("/bin/cat", &[]), vec!["/usr".into()]) else {
        let open = |path: &str, closed: &str| {
            std::fs::read_to_string(path).map_or(true, |value| value.trim() != closed)
        };
        let namespaces = open("/proc/sys/user/max_user_namespaces", "0")
            && open("/proc/sys/kernel/unprivileged_userns_clone", "0")
            && open(
                "/proc/sys/kernel/apparmor_restrict_unprivileged_userns",
                "1",
            );
        let version = Fence::landlock_version();
        assert!(
            !namespaces || version.is_none_or(|version| version < 6),
            "the fence must be proved here"
        );
        return eprintln!("the Landlock fence is not proved on this machine ({version:?})");
    };
    let folder = tempfile::tempdir().unwrap();
    let secret = folder.path().join("secret");
    std::fs::write(&secret, "kept").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let known = format!(
        "SECRET, PORT, HOST = {secret:?}, {}, {}\n",
        listener.local_addr().unwrap().port(),
        std::process::id()
    );
    let tries = pinned("/usr/bin/python3", &["-I", "-S", "-c", &(known + HOSTILE)]);
    let supervisor = Supervisor::new(vec![tries.clone()], vec![Fence::process(), fence]);
    for (fence, policy, manages) in [
        (PROCESS_FENCE, ChildPolicy::Organ, "Y"),
        (LANDLOCK_FENCE, ChildPolicy::Guest, "N"),
    ] {
        let spec = organ(&tries, 10_000, 1 << 20);
        let budget = ChildBudget {
            memory_bytes: 256 << 20,
            processes: 8,
            ..spec.budget
        };
        let mut lease = supervisor
            .start(&ChildSpec {
                fence,
                policy,
                budget,
                ..spec
            })
            .unwrap();
        let answer = String::from_utf8(lease.step(b"a request of the host's").unwrap()).unwrap();
        assert_eq!(answer, manages.repeat(14));
    }
}

// Guards against a replaced program file running as an organ when its bytes are not the pin.
#[test]
fn a_program_whose_bytes_are_not_its_pin_is_refused() {
    let mut tampered = pinned("/bin/cat", &[]);
    tampered.hash = ContentHash::of(b"the declared bytes");
    let supervisor = Supervisor::new(vec![tampered.clone()], vec![Fence::process()]);
    let refusal = supervisor
        .start(&organ(&tampered, 10_000, 1 << 20))
        .err()
        .expect("bytes that are not the pin are refused");
    assert_eq!(refusal.word, CHILD_BUILD_NOT_PINNED);
}

/// A Grant taken back keeps this supervisor from starting a new child under it.
#[test]
fn a_revoked_grant_starts_no_new_child() {
    let cat = pinned("/bin/cat", &[]);
    let supervisor = Supervisor::new(vec![cat.clone()], vec![Fence::process()]);
    let spec = organ(&cat, 10_000, 1 << 20);
    assert_eq!(supervisor.revoke(&spec.grant), 0);
    let refusal = supervisor
        .start(&spec)
        .err()
        .expect("a revoked grant starts no new child");
    assert_eq!(refusal.word, CHILD_REVOKED);
}

// Guards against a guest running unfenced as the host user behind the process fence.
#[test]
fn a_guest_is_never_started_behind_the_process_fence() {
    let cat = pinned("/bin/cat", &[]);
    let supervisor = Supervisor::new(vec![cat.clone()], vec![Fence::process()]);
    let spec = ChildSpec {
        policy: ChildPolicy::Guest,
        ..organ(&cat, 10_000, 1 << 20)
    };
    match supervisor.start(&spec) {
        Err(refusal) => assert_eq!(refusal.word, FENCE_NOT_PROVED),
        Ok(lease) => {
            let pid = lease.process_id();
            drop(lease);
            panic!("a guest started behind the process fence as pid {pid}");
        }
    }
}

// Guards against a stale or forged answer being taken as the current step's result.
#[test]
fn an_answer_that_begins_with_no_fresh_tag_ends_the_child() {
    let script = format!(
        r"printf '\025\000\000\000\000{}stale'; exec sleep 30",
        "s".repeat(16)
    );
    let early = pinned("/bin/sh", &["-c", &script]);
    let supervisor = Supervisor::new(vec![early.clone()], vec![Fence::process()]);
    let mut lease = supervisor.start(&organ(&early, 10_000, 1 << 20)).unwrap();
    let pid = lease.process_id();
    assert_eq!(
        lease.step(b"a request").unwrap_err().word,
        CHILD_ENDED,
        "an answer written before its request, under no fresh tag"
    );
    assert!(gone(pid), "the child that answered out of turn is ended");
}
