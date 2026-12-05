//! The host's supervisor of processes (`host_node::child`), on this machine's own programs (`cat`, `sleep`, `sh`)
//! as pinned builds. Each test proves a promise or a door of the supervisor.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::ContentHash;
use host_node::child::{
    CHILD_BUILD_NOT_DECLARED, CHILD_BUILD_NOT_PINNED, CHILD_OUT_OF_BUDGET, CHILD_REVOKED, ChildBudget, ChildPolicy, ChildSpec, FENCE_NOT_PROVED, Fence,
    PROCESS_FENCE, PinnedBuild, Supervisor,
};
use std::collections::BTreeSet;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod fenced_guest;
mod hostile;
mod landlock;

const BUDGET_SETTING: Name = Name::new("test.child_step_budget");

fn pinned(program: &str, args: &[&str]) -> PinnedBuild {
    let bytes = std::fs::read(program).expect("this machine has the program");
    PinnedBuild { hash: ContentHash::of(&bytes), program: program.into(), args: args.iter().map(|a| a.to_string()).collect() }
}

fn grant(name: &str) -> Id {
    Id::of(Purpose::new("test.child"), &[name.as_bytes()])
}

fn organ(build: &PinnedBuild, grant_name: &str, step_ms: u64, answer_bytes: u64) -> ChildSpec {
    let budget = ChildBudget { step: Duration::from_millis(step_ms), answer_bytes, frame_bytes: 4096, memory_bytes: 1 << 30, processes: 64, descriptors: 64, setting: BUDGET_SETTING };
    ChildSpec { policy: ChildPolicy::Organ, build: build.hash, fence: PROCESS_FENCE, grant: grant(grant_name), budget }
}

/// Whether the process is gone from this machine: ended and reaped.
fn gone(pid: u32) -> bool {
    !Path::new(&format!("/proc/{pid}")).exists()
}

/// Whether the process has ended: gone, or ended and not yet reaped by whoever is its parent now.
fn ended(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).map_or(true, |stat| stat.rsplit_once(") ").is_some_and(|(_, rest)| rest.starts_with('Z')))
}

/// The promise of the pipe: a message reaches the child in frames and its one answer comes back whole, an empty one
/// and one of many frames alike; a child that ends on its own when its input closes is reaped with its status.
#[test]
fn a_message_reaches_the_child_and_its_answer_comes_back_whole() {
    let cat = pinned("/bin/cat", &[]);
    let supervisor = Supervisor::new(vec![cat.clone()], vec![Fence::process()]);
    let mut lease = supervisor.start(&organ(&cat, "a", 10_000, 1 << 20)).expect("the pinned build starts");
    assert_eq!(lease.step(b"hello").expect("the child answers"), b"hello");
    let long: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    assert_eq!(lease.step(&long).expect("an answer of 25 frames"), long);
    assert_eq!(lease.step(b"").expect("an empty answer"), b"");
    let pid = lease.process_id();
    assert!(lease.reap().expect("cat ends when its input closes").success());
    assert!(gone(pid));
}

/// What the handles of a process lead to, its first three apart (a child's are its pipe and nowhere).
fn handles_beyond_the_first_three(pid: &str) -> BTreeSet<PathBuf> {
    let handles = std::fs::read_dir(format!("/proc/{pid}/fd")).expect("the process's handles");
    let numbers = handles.filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok()).filter(|fd| *fd > 2);
    numbers.filter_map(|fd| std::fs::read_link(format!("/proc/{pid}/fd/{fd}")).ok()).collect()
}

/// The door of what a child inherits: none of the host's environment, none of its open handles (a file and a
/// listening socket held on purpose among them; what the child opens itself is its own), standard error to nowhere,
/// and the working folder `/`.
#[test]
fn the_child_inherits_no_handle_and_no_environment_of_the_host() {
    let cat = pinned("/bin/cat", &[]);
    let held_file = std::fs::File::open("/bin/cat").expect("a file the host holds open");
    let held_socket = std::net::TcpListener::bind("127.0.0.1:0").expect("a socket the host holds open");
    assert!(std::env::vars_os().next().is_some(), "the host has an environment to leak");
    let supervisor = Supervisor::new(vec![cat.clone()], vec![Fence::process()]);
    let mut lease = supervisor.start(&organ(&cat, "a", 10_000, 1 << 20)).expect("the pinned build starts");
    // One answer first: the child has then finished its start (the kernel closes the inherited close-on-exec
    // handles only after the start returned).
    assert_eq!(lease.step(b"ready").expect("the child answers"), b"ready");
    let pid = lease.process_id();
    let hosts = handles_beyond_the_first_three("self");
    let held = [held_file.as_raw_fd(), held_socket.as_raw_fd()].map(|fd| std::fs::read_link(format!("/proc/self/fd/{fd}")));
    assert!(held.iter().all(|h| h.as_ref().is_ok_and(|h| hosts.contains(h))), "the host holds the file and the socket");
    let childs = handles_beyond_the_first_three(&pid.to_string());
    assert!(childs.is_disjoint(&hosts), "the child holds a handle of the host's: {:?}", childs.intersection(&hosts).collect::<Vec<_>>());
    assert_eq!(std::fs::read_link(format!("/proc/{pid}/fd/2")).expect("its error output"), Path::new("/dev/null"));
    assert!(std::fs::read(format!("/proc/{pid}/environ")).expect("the child's environment").is_empty());
    assert_eq!(std::fs::read_link(format!("/proc/{pid}/cwd")).expect("the child's folder"), Path::new("/"));
    drop((held_file, held_socket, lease));
    assert!(gone(pid));
}

/// The door of the deadline: the host alone ends a step past its time or past its bytes, kills and reaps the child
/// before the step answers, names the Setting that would let it through, and answers the same from then on. A
/// child that answers bytes that are no frames is ended the same way, with the frame's word.
#[test]
fn a_step_past_its_time_or_its_bytes_ends_the_child() {
    let (sleep, cat) = (pinned("/bin/sleep", &["30"]), pinned("/bin/cat", &[]));
    let no_frames = pinned("/bin/sh", &["-c", "printf '\\377\\377\\377\\377\\001'; exec sleep 30"]);
    let supervisor = Supervisor::new(vec![sleep.clone(), cat.clone(), no_frames.clone()], vec![Fence::process()]);

    let mut silent = supervisor.start(&organ(&sleep, "a", 200, 1 << 20)).expect("the pinned build starts");
    let (pid, began) = (silent.process_id(), Instant::now());
    let refusal = silent.step(b"are you there").expect_err("no answer within the step's time");
    assert!(refusal.word == CHILD_OUT_OF_BUDGET && refusal.why.contains(BUDGET_SETTING.as_str()), "{refusal:?}");
    assert!(began.elapsed() < Duration::from_secs(5) && gone(pid));
    assert_eq!(silent.step(b"again").expect_err("ended").word, CHILD_OUT_OF_BUDGET);

    let mut wordy = supervisor.start(&organ(&cat, "a", 10_000, 1_000)).expect("the pinned build starts");
    let pid = wordy.process_id();
    assert_eq!(wordy.step(&[7u8; 5_000]).expect_err("an answer over its bytes").word, CHILD_OUT_OF_BUDGET);
    assert!(gone(pid));

    let mut garbled = supervisor.start(&organ(&no_frames, "a", 10_000, 1 << 20)).expect("the pinned build starts");
    let pid = garbled.process_id();
    assert_eq!(garbled.step(b"hello").expect_err("bytes that are no frames").word, core_pack::words::ORGAN_FRAME);
    assert!(gone(pid));
}

/// The promise of a revoke: taking back a Grant ends every child that runs under it, and only those, before the
/// revoke returns; their leases answer "revoked" from then on.
#[test]
fn a_revoked_grant_ends_its_children_and_no_other() {
    let cat = pinned("/bin/cat", &[]);
    let supervisor = Supervisor::new(vec![cat.clone()], vec![Fence::process()]);
    let mut first = supervisor.start(&organ(&cat, "a", 10_000, 1 << 20)).expect("the pinned build starts");
    let mut second = supervisor.start(&organ(&cat, "a", 10_000, 1 << 20)).expect("the pinned build starts");
    let mut other = supervisor.start(&organ(&cat, "b", 10_000, 1 << 20)).expect("the pinned build starts");
    let pids = [first.process_id(), second.process_id()];
    assert_eq!(supervisor.revoke(&grant("a")), 2);
    assert!(pids.iter().all(|pid| gone(*pid)));
    assert_eq!(first.step(b"hello").expect_err("revoked").word, CHILD_REVOKED);
    assert_eq!(second.step(b"hello").expect_err("revoked").word, CHILD_REVOKED);
    assert_eq!(other.step(b"still here").expect("another Grant's child runs on"), b"still here");
    assert_eq!(supervisor.revoke(&grant("a")), 0);
}

/// The promise of a lease's end: a cancelled lease and a dropped one leave no process behind.
#[test]
fn a_cancelled_or_dropped_lease_leaves_no_process() {
    let sleep = pinned("/bin/sleep", &["30"]);
    let supervisor = Supervisor::new(vec![sleep.clone()], vec![Fence::process()]);
    let cancelled = supervisor.start(&organ(&sleep, "a", 10_000, 1 << 20)).expect("the pinned build starts");
    let pid = cancelled.process_id();
    cancelled.cancel();
    assert!(gone(pid));
    let dropped = supervisor.start(&organ(&sleep, "a", 10_000, 1 << 20)).expect("the pinned build starts");
    let pid = dropped.process_id();
    drop(dropped);
    assert!(gone(pid));
}

/// The door of a start, which fails closed: a guest behind a fence that does not confine it, a fence this host did
/// not prove, a build it did not declare, and a program whose bytes are not its pin's are refused, nothing started.
#[test]
fn a_start_this_host_cannot_hold_to_its_word_is_refused() {
    let cat = pinned("/bin/cat", &[]);
    let sleep_as_cat = PinnedBuild { program: "/bin/sleep".into(), ..cat.clone() };
    let supervisor = Supervisor::new(vec![cat.clone()], vec![Fence::process()]);
    let refused = |spec: &ChildSpec| supervisor.start(spec).err().expect("refused").word;

    let guest = ChildSpec { policy: ChildPolicy::Guest, ..organ(&cat, "a", 10_000, 1 << 20) };
    assert_eq!(refused(&guest), FENCE_NOT_PROVED);
    let unproved = ChildSpec { fence: Name::new("host.fence.namespaces"), ..organ(&cat, "a", 10_000, 1 << 20) };
    assert_eq!(refused(&unproved), FENCE_NOT_PROVED);
    assert_eq!(refused(&ChildSpec { build: ContentHash::of(b"no such build"), ..organ(&cat, "a", 10_000, 1 << 20) }), CHILD_BUILD_NOT_DECLARED);
    let swapped = Supervisor::new(vec![sleep_as_cat], vec![Fence::process()]);
    assert_eq!(swapped.start(&organ(&cat, "a", 10_000, 1 << 20)).err().expect("refused").word, CHILD_BUILD_NOT_PINNED);
}

/// The promise that no process outlives its lease: a child that left a process of its own running in the background
/// is cancelled, and that process ends with it.
#[test]
fn a_process_the_child_started_ends_with_its_lease() {
    let forks = pinned("/bin/bash", &["-c", "head -c 5 >&2; printf '\\027\\000\\000\\000\\000'; head -c 16; sleep 30 & printf '%07d' $!; wait"]);
    let supervisor = Supervisor::new(vec![forks.clone()], vec![Fence::process()]);
    let mut lease = supervisor.start(&organ(&forks, "a", 10_000, 1 << 20)).expect("the pinned build starts");
    let started: u32 = String::from_utf8(lease.step(b"go").expect("the number of its process")).expect("digits").parse().expect("a number");
    assert!(!gone(started), "the child's own process runs");
    lease.cancel();
    let until = Instant::now() + Duration::from_secs(5);
    while !gone(started) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(gone(started), "the child's own process ended with the lease");
}

/// The promise of the organ port (J5): the host's `OrganRunner` starts a declared build under the judged Grant and
/// budget, holds the lease so the organ runs on after the start, and hands the lease to its caller; a build the host
/// did not declare starts nothing; a revoke of the Grant ends the organ.
#[test]
fn the_organ_port_starts_a_declared_build_and_hands_over_its_lease() {
    use core_pack::{OrganBuild, OrganRunner};
    use host_node::child::OrganStarter;
    let cat = pinned("/bin/cat", &[]);
    let supervisor = Supervisor::new(vec![cat.clone()], vec![Fence::process()]);
    let judged = organ(&cat, "a", 10_000, 1 << 20);
    let build = OrganBuild { platform: "x86_64-unknown-linux-gnu".into(), hash: cat.hash, bytes: 0 };
    let starter = OrganStarter::new(&supervisor, PROCESS_FENCE, judged.grant, judged.budget.clone());
    starter.start(&build).expect("a declared build starts");
    let mut lease = starter.lease().expect("the lease of the organ it started");
    assert_eq!(lease.step(b"a request of the organ's").expect("the organ answers"), b"a request of the organ's");
    let unknown = OrganBuild { hash: ContentHash::of(b"no such build"), ..build };
    let starter = OrganStarter::new(&supervisor, PROCESS_FENCE, judged.grant, judged.budget.clone());
    assert_eq!(starter.start(&unknown).err().expect("refused").word, CHILD_BUILD_NOT_DECLARED);
    assert!(starter.lease().is_none());
    let pid = lease.process_id();
    assert_eq!(supervisor.revoke(&judged.grant), 1);
    assert!(gone(pid));
}
