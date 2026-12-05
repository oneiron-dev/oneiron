//! A hostile child's moves against the supervisor (the second reading of the supervisor, its HIGH lines): each test
//! makes the move and proves the door that stops it. The child scripts answer through [`ASK`]: they echo the tag the
//! host put before each request, as an honest organ does.

use super::{BUDGET_SETTING, gone, grant, handles_beyond_the_first_three, organ, pinned};
use core_pack::words::ORGAN_FRAME;
use core_pack_api::ContentHash;
use host_node::child::{CHILD_ENDED, CHILD_REVOKED, ChildBudget, ChildPolicy, ChildSpec, Fence, LANDLOCK_FENCE, PROCESS_FENCE, Supervisor};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::time::Duration;

/// The Python of a child that reads one request (its tag is the first 16 bytes) and answers with that tag.
pub(super) const ASK: &str = "import os, sys\n\
def ask():\n    n = int.from_bytes(sys.stdin.buffer.read(5)[:4], 'little')\n    return sys.stdin.buffer.read(n)[:16]\n\
def answer(tag, out):\n    sys.stdout.buffer.write((len(tag) + len(out)).to_bytes(4, 'little') + b'\\0' + tag + out)\n    sys.stdout.buffer.flush()\n";

/// A request of at least 16 bytes.
pub(super) const REQUEST: &[u8] = b"a request of the host's";

pub(super) fn python(script: &str) -> host_node::child::PinnedBuild {
    pinned("/usr/bin/python3", &["-I", "-S", "-c", &format!("{ASK}{script}")])
}

fn landlock() -> Option<Fence> {
    super::landlock::proved()
}

/// Leaves `fd` open across an exec, as a library of the host's might (one that opens without close-on-exec).
#[allow(unsafe_code)] // one fcntl(F_SETFD, 0): the test makes the descriptor a careless library would leave
fn leave_open_across_exec(fd: i32) {
    // SAFETY: the call passes integers only.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!("syscall", inlateout("rax") 72isize => _, in("rdi") fd as isize, in("rsi") 2isize, in("rdx") 0isize,
            lateout("rcx") _, lateout("r11") _, options(nostack));
    }
    // SAFETY: as above.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        std::arch::asm!("svc 0", in("x8") 25usize, inlateout("x0") fd as isize => _, in("x1") 2isize, in("x2") 0isize, options(nostack));
    }
    let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{fd}")).expect("the descriptor's flags");
    let flags = info.lines().find_map(|l| l.strip_prefix("flags:")).and_then(|f| u32::from_str_radix(f.trim(), 8).ok()).expect("flags");
    assert_eq!(flags & 0o2_000_000, 0, "the descriptor is left open across an exec");
}

/// The door of the host's descriptors: a file and a socket the host leaves open across an exec on purpose (no
/// close-on-exec) reach no child, behind either fence; only the pipe and the error output do.
#[test]
fn a_child_holds_no_descriptor_the_host_left_open_across_an_exec() {
    let cat = pinned("/bin/cat", &[]);
    let file = std::fs::File::open("/bin/cat").expect("a file the host holds");
    let socket = std::net::TcpListener::bind("127.0.0.1:0").expect("a socket the host holds");
    leave_open_across_exec(file.as_raw_fd());
    leave_open_across_exec(socket.as_raw_fd());
    let held: Vec<PathBuf> = [file.as_raw_fd(), socket.as_raw_fd()].iter().map(|fd| std::fs::read_link(format!("/proc/self/fd/{fd}")).expect("held")).collect();
    let fences: Vec<(Fence, ChildPolicy)> = [(Fence::process(), ChildPolicy::Organ)].into_iter().chain(landlock().map(|f| (f, ChildPolicy::Guest))).collect();
    for (fence, policy) in fences {
        let spec = ChildSpec { policy, fence: fence.name().clone(), ..organ(&cat, "a", 10_000, 1 << 20) };
        let supervisor = Supervisor::new(vec![cat.clone()], vec![fence]);
        let mut lease = supervisor.start(&spec).expect("the pinned build starts");
        assert!(lease.step(REQUEST).expect("the child answers").ends_with(REQUEST));
        // Behind the Landlock fence the started process only waits on the guest: the guest's table is the one to read.
        let childs = handles_beyond_the_first_three(&lease.guest_id().unwrap_or(lease.process_id()).to_string());
        assert!(held.iter().all(|h| !childs.contains(h)), "behind {}, the child holds a descriptor of the host's: {childs:?}", spec.fence);
    }
    drop((file, socket));
}

/// The door of metadata: behind the Landlock fence a child changes neither the mode nor the times of a file of the
/// host's user (Landlock's rights on files do not cover them; the system-call filter refuses them). Behind the
/// process fence the same script changes both.
#[test]
fn a_child_behind_the_landlock_fence_changes_no_metadata() {
    let Some(fence) = landlock() else { return super::landlock::not_proved_here() };
    let folder = std::env::temp_dir().join(format!("host-node-metadata-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder of the test's");
    let file = folder.join("kept");
    std::fs::write(&file, b"kept").expect("a file of the host's user");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).expect("its mode");
    let tries = python(&format!(
        "tag = ask(); r = b''\nfor f in (lambda: os.chmod({p:?}, 0o777), lambda: os.utime({p:?}, (0, 0))):\n    try:\n        f(); r += b'Y'\n    except OSError:\n        r += b'N'\nanswer(tag, r)\n",
        p = file.display().to_string()
    ));
    let supervisor = Supervisor::new(vec![tries.clone()], vec![Fence::process(), fence]);
    let answer = |fence, policy| {
        let spec = ChildSpec { policy, fence, ..organ(&tries, "a", 10_000, 1 << 20) };
        supervisor.start(&spec).expect("the pinned build starts").step(REQUEST).expect("the script answers")
    };
    let before = std::fs::metadata(&file).expect("its metadata");
    assert!(answer(LANDLOCK_FENCE, ChildPolicy::Guest).ends_with(b"NN"), "behind the Landlock fence it changes none");
    let after = std::fs::metadata(&file).expect("its metadata");
    assert_eq!((after.mode(), after.mtime()), (before.mode(), before.mtime()), "the file's mode and time are as they were");
    assert!(answer(PROCESS_FENCE, ChildPolicy::Organ).ends_with(b"YY"), "behind the process fence it changes both");
    std::fs::remove_dir_all(&folder).expect("the test's folder is removed");
}

/// The door of the pinned bytes: what runs is a sealed copy of the bytes that were hashed, never the program's path
/// read again, so a program file written after its check is not what runs.
#[test]
fn the_bytes_that_run_are_a_sealed_copy_of_the_pinned_bytes() {
    let cat = pinned("/bin/cat", &[]);
    let supervisor = Supervisor::new(vec![cat.clone()], vec![Fence::process()]);
    let mut lease = supervisor.start(&organ(&cat, "a", 10_000, 1 << 20)).expect("the pinned build starts");
    assert!(lease.step(REQUEST).expect("the child answers").ends_with(REQUEST));
    let exe = format!("/proc/{}/exe", lease.process_id());
    let runs = std::fs::read_link(&exe).expect("what the child runs");
    assert!(runs.to_string_lossy().starts_with("/memfd:"), "the child runs a sealed copy, not {runs:?}");
    assert_eq!(ContentHash::of(&std::fs::read(&exe).expect("its bytes")), cat.hash, "the bytes that run are the pinned bytes");
}

/// The door of a revoke: a Grant taken back stays taken back, so a start under it afterwards is refused and nothing
/// runs.
#[test]
fn a_start_under_a_revoked_grant_is_refused() {
    let cat = pinned("/bin/cat", &[]);
    let supervisor = Supervisor::new(vec![cat.clone()], vec![Fence::process()]);
    assert_eq!(supervisor.revoke(&grant("taken back")), 0);
    let refused = supervisor.start(&organ(&cat, "taken back", 10_000, 1 << 20)).err().expect("refused");
    assert_eq!(refused.word, CHILD_REVOKED);
    let mut other = supervisor.start(&organ(&cat, "another", 10_000, 1 << 20)).expect("another Grant's child starts");
    assert!(other.step(REQUEST).expect("it answers").ends_with(REQUEST));
}

/// The door of correlation: a child that answers a request it was not asked (it writes its next answer before the
/// next request, with the last tag it saw) is ended, and its answer is not taken for the next request's.
#[test]
fn an_answer_to_a_request_not_asked_ends_the_child() {
    let early = python("import time\ntag = ask(); answer(tag, b'first')\ntime.sleep(0.3); answer(tag, b'stray')\ntime.sleep(30)\n");
    let supervisor = Supervisor::new(vec![early.clone()], vec![Fence::process()]);
    let mut lease = supervisor.start(&organ(&early, "a", 10_000, 1 << 20)).expect("the pinned build starts");
    let pid = lease.process_id();
    assert!(lease.step(REQUEST).expect("the first answer").ends_with(b"first"));
    let refusal = lease.step(REQUEST).expect_err("the stray answer is no answer to the second request");
    assert_eq!(refusal.word, CHILD_ENDED, "{refusal:?}");
    assert!(gone(pid));
}

/// The door of the host's memory: a child that streams frames which carry nothing (each says another follows) is
/// ended at its first such frame, not when the step's time runs out.
#[test]
fn frames_that_carry_nothing_end_the_child_at_once() {
    let empty = python("ask()\nwhile True:\n    sys.stdout.buffer.write(b'\\0\\0\\0\\0\\1' * 4096)\n");
    let supervisor = Supervisor::new(vec![empty.clone()], vec![Fence::process()]);
    let budget = ChildBudget { step: Duration::from_secs(20), answer_bytes: 1 << 20, frame_bytes: 4096, memory_bytes: 1 << 30, processes: 64, descriptors: 64, setting: BUDGET_SETTING };
    let mut lease = supervisor.start(&ChildSpec { budget, ..organ(&empty, "a", 20_000, 1 << 20) }).expect("the pinned build starts");
    let pid = lease.process_id();
    let refusal = lease.step(REQUEST).expect_err("frames that carry nothing are no answer");
    assert_eq!(refusal.word, ORGAN_FRAME, "ended at the first empty frame, not at the step's end: {refusal:?}");
    assert!(gone(pid));
}

/// The door of a revoke against starts on other threads, whatever order they meet in: once the revoke returns, every
/// child of the Grant that was started is gone and its lease answers "revoked", and every other start was refused.
/// Rounds run until both sides were met: a start before the revoke and one after it.
#[test]
fn a_revoke_wins_against_starts_on_other_threads() {
    let cat = pinned("/bin/cat", &[]);
    let supervisor = std::sync::Arc::new(Supervisor::new(vec![cat.clone()], vec![Fence::process()]));
    let (mut started, mut refused) = (0, 0);
    for round in 0.. {
        assert!(round < 50, "both sides met within 50 rounds ({started} started, {refused} refused)");
        let name = format!("raced {round}");
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let (supervisor, spec) = (supervisor.clone(), organ(&cat, &name, 10_000, 1 << 20));
                std::thread::spawn(move || (0..4).map(|_| supervisor.start(&spec)).collect::<Vec<_>>())
            })
            .collect();
        std::thread::sleep(Duration::from_millis(3));
        supervisor.revoke(&grant(&name));
        for start in threads.into_iter().flat_map(|t| t.join().expect("the thread ends")) {
            match start {
                Ok(mut lease) => {
                    assert!(gone(lease.process_id()), "a child started before the revoke is gone after it");
                    assert_eq!(lease.step(REQUEST).expect_err("revoked").word, CHILD_REVOKED);
                    started += 1;
                }
                Err(refusal) => {
                    assert_eq!(refusal.word, CHILD_REVOKED);
                    refused += 1;
                }
            }
        }
        if started > 0 && refused > 0 {
            break;
        }
    }
}

/// The door of a second revoke: two revokes of the same Grant on two threads both return only when every child of
/// the Grant is ended and reaped, and each child is counted by one of them.
#[test]
fn a_second_revoke_of_the_same_grant_waits_for_its_children_to_end() {
    let cat = pinned("/bin/cat", &[]);
    let supervisor = std::sync::Arc::new(Supervisor::new(vec![cat.clone()], vec![Fence::process()]));
    for round in 0..10 {
        let name = format!("revoked twice {round}");
        let leases: Vec<_> = (0..12).map(|_| supervisor.start(&organ(&cat, &name, 10_000, 1 << 20)).expect("the pinned build starts")).collect();
        let pids: std::sync::Arc<Vec<u32>> = std::sync::Arc::new(leases.iter().map(|lease| lease.process_id()).collect());
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let revokers: Vec<_> = (0..2)
            .map(|_| {
                let (supervisor, barrier, pids, name) = (supervisor.clone(), barrier.clone(), pids.clone(), name.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    let ended = supervisor.revoke(&grant(&name));
                    (ended, pids.iter().filter(|pid| !gone(**pid)).count())
                })
            })
            .collect();
        let results: Vec<(usize, usize)> = revokers.into_iter().map(|t| t.join().expect("the revoker ends")).collect();
        assert!(results.iter().all(|(_, running)| *running == 0), "a revoke returned while a child of its Grant ran: {results:?}");
        assert_eq!(results.iter().map(|(ended, _)| ended).sum::<usize>(), 12, "each child is counted once: {results:?}");
        drop(leases);
    }
}

/// The door of a request written whole: a child that answers with the request's tag before it read the rest of the
/// request, and then closes its input, is ended; the tag correlates an answer with its request, it does not prove the
/// request was read.
#[test]
fn an_answer_before_the_whole_request_was_written_ends_the_child() {
    let early = python("import time\nsys.stdin.buffer.read(5); tag = sys.stdin.buffer.read(16)\nanswer(tag, b'early'); os.close(0); time.sleep(30)\n");
    let supervisor = Supervisor::new(vec![early.clone()], vec![Fence::process()]);
    let mut lease = supervisor.start(&organ(&early, "a", 10_000, 1 << 20)).expect("the pinned build starts");
    let pid = lease.process_id();
    let refusal = lease.step(&vec![7u8; 1 << 20]).expect_err("an answer to a request the child did not read is no answer");
    assert_eq!(refusal.word, CHILD_ENDED, "{refusal:?}");
    assert!(gone(pid));
}

/// The door of a build's arguments: two declared builds of the same bytes with other arguments are one pin with two
/// meanings, so a start of that pin is refused and nothing runs; the same build declared twice is one build.
#[test]
fn a_pin_declared_twice_with_other_arguments_starts_nothing() {
    let (short, long) = (pinned("/bin/sleep", &["1"]), pinned("/bin/sleep", &["30"]));
    let supervisor = Supervisor::new(vec![short.clone(), long], vec![Fence::process()]);
    let refused = supervisor.start(&organ(&short, "a", 10_000, 1 << 20)).err().expect("refused");
    assert_eq!(refused.word, host_node::child::CHILD_BUILD_NOT_DECLARED, "{refused:?}");
    let twice = Supervisor::new(vec![short.clone(), short.clone()], vec![Fence::process()]);
    twice.start(&organ(&short, "a", 10_000, 1 << 20)).expect("the same build declared twice starts");
}
