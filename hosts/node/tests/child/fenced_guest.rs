//! A guest behind the Landlock fence, held for its whole life (the third reading of the supervisor, its HIGH lines):
//! it opens no socket of any family, sees nothing of the file system outside its readable folders, not even a file's
//! metadata, and is bounded in memory, processes and processor time from its start until it is reaped, not only
//! within a step. Each test makes the hostile move behind the process fence too, where it succeeds.

use super::hostile::{REQUEST, python};
use super::landlock::{not_proved_here, proved};
use super::{ended, organ};
use host_node::child::{ChildBudget, ChildPolicy, ChildSpec, Fence, LANDLOCK_FENCE, LANDLOCK_RUN_FENCE, PROCESS_FENCE, PinnedBuild, Supervisor};
use std::time::Duration;

/// What `tries` answers to one request behind the process fence and behind the Landlock fence.
fn behind_both(fence: Fence, tries: &PinnedBuild, budget: impl Fn(ChildBudget) -> ChildBudget) -> [String; 2] {
    let supervisor = Supervisor::new(vec![tries.clone()], vec![Fence::process(), fence]);
    [(PROCESS_FENCE, ChildPolicy::Organ), (LANDLOCK_FENCE, ChildPolicy::Guest)].map(|(fence, policy)| {
        let spec = organ(tries, "a", 10_000, 1 << 20);
        let spec = ChildSpec { policy, fence, budget: budget(spec.budget.clone()), ..spec };
        let mut lease = supervisor.start(&spec).expect("the pinned build starts");
        String::from_utf8(lease.step(REQUEST).expect("the script answers")).expect("letters")
    })
}

/// The door of sockets: behind the Landlock fence a guest makes no socket of any family (a Unix datagram socket, a
/// connected pair, IPv4, IPv6, netlink): the system-call filter lets through only the calls a guest needs, and no
/// socket call is one of them. Behind the process fence it makes all five.
#[test]
fn a_guest_behind_the_landlock_fence_opens_no_socket_of_any_family() {
    let Some(fence) = proved() else { return not_proved_here() };
    let tries = python(
        "import socket\ntag = ask(); r = b''\n\
         for make in (lambda: socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM), lambda: socket.socketpair(), \
         lambda: socket.socket(socket.AF_INET), lambda: socket.socket(socket.AF_INET6, socket.SOCK_DGRAM), \
         lambda: socket.socket(16, socket.SOCK_RAW, 0)):\n    try:\n        make(); r += b'Y'\n    except OSError:\n        r += b'N'\n\
         answer(tag, r)\n",
    );
    let [organ, guest] = behind_both(fence, &tries, |b| b);
    assert_eq!(organ, "YYYYY", "behind the process fence the script makes all five");
    assert_eq!(guest, "NNNNN", "behind the Landlock fence it makes none");
}

/// The door of metadata reads: behind the Landlock fence a guest cannot learn that a file outside its readable
/// folders exists (stat of a file of the host's user, of its folder, of `/etc/passwd`, and access to it), while it
/// still sees beneath its readable folder. Behind the process fence it sees all of them.
#[test]
fn a_guest_behind_the_landlock_fence_sees_no_metadata_outside_its_readable_folders() {
    let Some(fence) = proved() else { return not_proved_here() };
    let folder = std::env::temp_dir().join(format!("host-node-view-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder of the test's");
    let secret = folder.join("secret");
    std::fs::write(&secret, b"kept").expect("a file of the host's user");
    let tries = python(&format!(
        "tag = ask(); r = b''\nfor p in ({s:?}, {f:?}, '/etc/passwd'):\n    try:\n        os.stat(p); r += b'Y'\n    except OSError:\n        r += b'N'\n\
         r += b'Y' if os.access('/etc/passwd', os.F_OK) else b'N'\nr += b'Y' if os.path.isdir('/usr/bin') else b'N'\nanswer(tag, r)\n",
        s = secret.display().to_string(),
        f = folder.display().to_string(),
    ));
    let [organ, guest] = behind_both(fence, &tries, |b| b);
    assert_eq!(organ, "YYYYY", "behind the process fence the script sees all five");
    assert_eq!(guest, "NNNNY", "behind the Landlock fence it sees only beneath its readable folder");
    std::fs::remove_dir_all(&folder).expect("the test's folder is removed");
}

/// The door of memory and processes: behind the Landlock fence a guest starts no more processes than its budget
/// names (itself among them) and holds no more memory in one process than its budget names. Behind the process fence
/// the same script starts 32 and takes a GiB.
#[test]
fn a_guest_behind_the_landlock_fence_is_held_to_its_memory_and_processes() {
    let Some(fence) = proved() else { return not_proved_here() };
    let tries = python(
        "import time\ntag = ask(); n = 0\nfor i in range(32):\n    try:\n        pid = os.fork()\n    except OSError:\n        break\n\
         \x20   if pid == 0:\n        time.sleep(60); os._exit(0)\n    n += 1\n\
         try:\n    kept = bytearray(1 << 30); m = 'Y'\nexcept MemoryError:\n    m = 'N'\nanswer(tag, f'{n} {m}'.encode())\n",
    );
    let [organ, guest] = behind_both(fence, &tries, |b| ChildBudget { memory_bytes: 256 << 20, processes: 8, ..b });
    assert_eq!(organ, "32 Y", "behind the process fence nothing bounds it");
    let (started, memory) = guest.split_once(' ').expect("two answers");
    assert!(started.parse::<u32>().expect("a number") < 8, "behind the Landlock fence at most 8 processes run, the guest's own among them: {guest}");
    assert_eq!(memory, "N", "behind the Landlock fence a GiB is refused under a budget of 256 MiB");
}

/// The door of descriptors: behind the Landlock fence a guest holds no more descriptors than its budget names, so
/// its pipes hold no more of the kernel's memory than that (rd-c-host-runner-4's LOW). Behind the process fence the
/// same script makes 200 pipes.
#[test]
fn a_guest_behind_the_landlock_fence_is_held_to_its_descriptors() {
    let Some(fence) = proved() else { return not_proved_here() };
    let tries = python(
        "tag = ask(); kept = []\nfor i in range(200):\n    try:\n        kept.append(os.pipe())\n    except OSError:\n        break\n\
         answer(tag, str(len(kept)).encode())\n",
    );
    let [organ, guest] = behind_both(fence, &tries, |b| ChildBudget { descriptors: 32, ..b });
    assert_eq!(organ, "200", "behind the process fence nothing bounds it");
    assert!(guest.parse::<u32>().expect("a number") < 16, "behind the Landlock fence two descriptors a pipe stay below 32: {guest}");
}

/// The processor time a process spent, in the kernel's ticks.
fn ticks(pid: u32) -> u64 {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).expect("the process's figures");
    let after_name = stat.rsplit_once(')').expect("the name in brackets").1;
    let fields: Vec<&str> = after_name.split_whitespace().collect();
    fields[11].parse::<u64>().expect("user time") + fields[12].parse::<u64>().expect("system time")
}

/// The door of the time between steps: a guest behind the Landlock fence that spins from its start and again after
/// each answer spends no processor time before its first step or between its steps (it is held stopped while no
/// request waits), and still answers the next step.
#[test]
fn a_guest_behind_the_landlock_fence_spends_no_processor_time_between_its_steps() {
    let Some(fence) = proved() else { return not_proved_here() };
    let spins = python(
        "import select\ndef idle():\n    while not select.select([0], [], [], 0)[0]:\n        pass\n\
         idle(); tag = ask(); answer(tag, b'one'); idle(); tag = ask(); answer(tag, b'two')\n",
    );
    let supervisor = Supervisor::new(vec![spins.clone()], vec![fence]);
    let spec = ChildSpec { policy: ChildPolicy::Guest, fence: LANDLOCK_FENCE, ..organ(&spins, "a", 10_000, 1 << 20) };
    let mut lease = supervisor.start(&spec).expect("the pinned build starts");
    let pid = lease.guest_id().expect("the guest waits at its gate");
    std::thread::sleep(Duration::from_millis(500));
    let before_first = ticks(pid);
    assert!(before_first <= 5, "before its first step the guest spent {before_first} ticks");
    assert_eq!(lease.step(REQUEST).expect("the first answer"), b"one");
    let after_first = ticks(pid);
    std::thread::sleep(Duration::from_millis(500));
    let spent = ticks(pid) - after_first;
    assert!(spent <= 5, "between its steps the guest spent {spent} ticks");
    assert_eq!(lease.step(REQUEST).expect("the second answer"), b"two");
    lease.cancel();
    assert!(ended(pid), "the guest ended with its lease");
}

/// The door of the time before the first request: a guest behind the Landlock fence whose program would spin from
/// its first instruction runs no instruction of it before its first request. Until then it waits at its gate, still
/// the host's own program (its exec not made), and spends no processor time; at its first request its program runs.
/// After its answer the guest waits for a second request that never comes, so it cannot have ended (and left a
/// zombie whose program no longer reads) when the test reads its program; the lease ends it.
#[test]
fn a_guest_behind_the_landlock_fence_runs_no_instruction_before_its_first_request() {
    let Some(fence) = proved() else { return not_proved_here() };
    let spins = python("import select\nwhile not select.select([0], [], [], 0)[0]:\n    pass\ntag = ask(); answer(tag, b'ran'); ask()\n");
    let supervisor = Supervisor::new(vec![spins.clone()], vec![fence]);
    let spec = ChildSpec { policy: ChildPolicy::Guest, fence: LANDLOCK_FENCE, ..organ(&spins, "a", 10_000, 1 << 20) };
    let mut lease = supervisor.start(&spec).expect("the pinned build starts");
    let guest = lease.guest_id().expect("the guest waits at its gate");
    let program = || std::fs::read_link(format!("/proc/{guest}/exe")).unwrap_or_else(|e| panic!("the guest's program: {e}; {:?}", std::fs::read_to_string(format!("/proc/{guest}/status"))));
    let waiting = ticks(guest);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(ticks(guest), waiting, "the guest spent processor time before its first request");
    assert_eq!(program(), std::fs::read_link("/proc/self/exe").expect("the host's program"), "the guest's program was run before its first request");
    assert_eq!(lease.step(REQUEST).expect("the first answer"), b"ran");
    assert!(program().to_string_lossy().contains("host-node-build"), "at its first request the guest runs its sealed program: {:?}", program());
}

/// The door of the calls that name a process: behind the Landlock fence a guest is the first process of its own
/// process-id namespace (its id is 1, its parent's 0), and prlimit64, sched_getaffinity, getpriority, getpgid and
/// getsid answer it only for 0, itself: neither the host's id nor its own id by number is let through, so it can
/// neither read nor lower the host's limits. Behind the process fence the same script reaches all ten.
#[test]
fn a_guest_behind_the_landlock_fence_names_no_process_but_itself() {
    let Some(fence) = proved() else { return not_proved_here() };
    let tries = python(&format!(
        "import resource\ntag = ask(); r = b''\nfor p in ({host}, os.getpid()):\n\
         \x20   for call in (lambda: resource.prlimit(p, resource.RLIMIT_NOFILE), lambda: os.sched_getaffinity(p), \
         lambda: os.getpriority(os.PRIO_PROCESS, p), lambda: os.getpgid(p), lambda: os.getsid(p)):\n\
         \x20       try:\n            call(); r += b'Y'\n        except OSError:\n            r += b'N'\n\
         r += b' Y' if resource.prlimit(0, resource.RLIMIT_NOFILE) else b' N'\n\
         answer(tag, r + f' {{os.getpid()}} {{os.getppid()}}'.encode())\n",
        host = std::process::id(),
    ));
    let [organ, guest] = behind_both(fence, &tries, |b| b);
    assert!(organ.starts_with("YYYYYYYYYY Y "), "behind the process fence the script names the host and itself: {organ}");
    assert_eq!(guest, "NNNNNNNNNN Y 1 0", "behind the Landlock fence it names no process but itself, by 0");
}

/// The door of a run's folder (the sandbox runner, `host_node::sandbox_run`): behind the Landlock fence with a run's
/// folder a guest writes a file beneath that folder, and a write beside it (in the folder's parent) is refused and
/// leaves nothing; behind the Landlock fence without one, the write beneath the folder is refused too.
#[test]
fn a_guest_behind_the_run_fence_writes_beneath_its_run_folder_and_nowhere_else() {
    let Some(plain) = proved() else { return not_proved_here() };
    let run = std::env::temp_dir().join(format!("host-node-run-{}", std::process::id()));
    std::fs::create_dir_all(&run).expect("a run's folder");
    let (inside, outside) = (run.join("inside"), run.with_extension("outside"));
    let tries = python(&format!(
        "tag = ask(); r = b''\nfor p in ({i:?}, {o:?}):\n    try:\n        open(p, 'w').write('x'); r += b'Y'\n    except OSError:\n        r += b'N'\nanswer(tag, r)\n",
        i = inside.display().to_string(),
        o = outside.display().to_string(),
    ));
    let fence = Fence::landlock_run(&tries, vec![std::path::PathBuf::from("/usr")], run.clone()).expect("proved where the plain fence is");
    let answers = [(fence, LANDLOCK_RUN_FENCE), (plain, LANDLOCK_FENCE)].map(|(fence, name)| {
        let supervisor = Supervisor::new(vec![tries.clone()], vec![fence]);
        let spec = ChildSpec { policy: ChildPolicy::Guest, fence: name, ..organ(&tries, "a", 10_000, 1 << 20) };
        let mut lease = supervisor.start(&spec).expect("the pinned build starts");
        let answer = String::from_utf8(lease.step(REQUEST).expect("the script answers")).expect("letters");
        let _ = std::fs::remove_file(&inside);
        answer
    });
    assert_eq!(answers, ["YN".to_string(), "NN".to_string()], "only behind the run's fence, and only beneath its folder");
    assert!(!outside.exists(), "nothing was written beside the run's folder");
    std::fs::remove_dir_all(&run).expect("the test's folder is removed");
}
