//! The Landlock fence of Linux (`Fence::landlock`), on this machine. Where the kernel does not prove it (Landlock
//! older than version 6, no user namespace), the first test proves the door that is left: a guest is refused.

use super::{gone, organ, pinned};
use host_node::child::{ChildPolicy, ChildSpec, FENCE_NOT_PROVED, Fence, LANDLOCK_FENCE, PROCESS_FENCE, Supervisor};
use std::net::TcpListener;
use std::path::PathBuf;

fn proved() -> Option<Fence> {
    Fence::landlock(&pinned("/bin/cat", &[]), vec![PathBuf::from("/usr")])
}

/// The promise of a confining fence, and its door: where the fence is proved, a guest starts behind it and talks
/// through its pipe; where it is not, a guest is refused and nothing runs behind a weaker fence.
#[test]
fn a_guest_starts_behind_the_landlock_fence_only_where_it_is_proved() {
    let cat = pinned("/bin/cat", &[]);
    let guest = ChildSpec { policy: ChildPolicy::Guest, fence: LANDLOCK_FENCE, ..organ(&cat, "a", 10_000, 1 << 20) };
    let Some(fence) = proved() else {
        eprintln!("the Landlock fence is not proved on this machine: only its refusal is tested");
        let supervisor = Supervisor::new(vec![cat], vec![Fence::process()]);
        assert_eq!(supervisor.start(&guest).err().expect("refused").word, FENCE_NOT_PROVED);
        return;
    };
    assert!(fence.confines() && *fence.name() == LANDLOCK_FENCE);
    let supervisor = Supervisor::new(vec![cat], vec![fence]);
    let mut lease = supervisor.start(&guest).expect("a guest starts behind a fence that confines it");
    assert_eq!(lease.step(b"hello").expect("the guest answers"), b"hello");
    let pid = lease.process_id();
    lease.cancel();
    assert!(gone(pid));
}

/// The door of the Landlock fence: one script, which tries to read a file of the host's, write one, reach a socket
/// of this machine's loopback and signal the host's process, does all four behind the process fence and none behind
/// the Landlock fence.
#[test]
fn a_child_behind_the_landlock_fence_reads_writes_and_reaches_nothing_outside_it() {
    let Some(fence) = proved() else { return };
    let folder = std::env::temp_dir().join(format!("host-node-fence-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder of the test's");
    let secret = folder.join("secret");
    std::fs::write(&secret, b"kept").expect("a file of the host's");
    let listener = TcpListener::bind("127.0.0.1:0").expect("a socket on this machine's loopback");
    let port = listener.local_addr().expect("its port").port();
    let script = format!(
        "read -r -N 2 x; r=N; (exec 3<'{}') && r=Y; w=N; (exec 3>'{}') && w=Y; n=N; (exec 3<>/dev/tcp/127.0.0.1/{port}) && n=Y; \
         k=N; kill -0 {} && k=Y; printf '\\004\\000\\000\\000\\000%s%s%s%s' $r $w $n $k",
        secret.display(),
        folder.join("written").display(),
        std::process::id(),
    );
    let tries = pinned("/bin/bash", &["-c", &script]);
    let supervisor = Supervisor::new(vec![tries.clone()], vec![Fence::process(), fence]);
    let answer = |fence, policy| {
        let spec = ChildSpec { policy, fence, ..organ(&tries, "a", 10_000, 1 << 20) };
        let mut lease = supervisor.start(&spec).expect("the pinned build starts");
        String::from_utf8(lease.step(b"go").expect("the script answers")).expect("letters")
    };
    assert_eq!(answer(PROCESS_FENCE, ChildPolicy::Organ), "YYYY", "behind the process fence the script reaches all four");
    assert_eq!(answer(LANDLOCK_FENCE, ChildPolicy::Guest), "NNNN", "behind the Landlock fence it reaches none");
    drop(listener);
    std::fs::remove_dir_all(&folder).expect("the test's folder is removed");
}

/// The door of a socket that is a file: Landlock lets a child connect to a named Unix socket of this machine (a
/// session bus, an agent's socket); behind the Landlock fence the child can make no Unix socket, so it reaches none.
/// The probe is this machine's Python, as the workspace's tools are.
#[test]
fn a_child_behind_the_landlock_fence_reaches_no_socket_that_is_a_file() {
    let Some(fence) = proved() else { return };
    let path = std::env::temp_dir().join(format!("host-node-fence-socket-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let listener = std::os::unix::net::UnixListener::bind(&path).expect("a socket that is a file");
    let script = format!(
        "import socket, sys\nsys.stdin.buffer.read(7)\ntry:\n    socket.socket(socket.AF_UNIX).connect({:?}); r = b'Y'\nexcept OSError:\n    r = b'N'\nsys.stdout.buffer.write(b'\\x01\\x00\\x00\\x00\\x00' + r)\nsys.stdout.buffer.flush()\n",
        path.display().to_string(),
    );
    let tries = pinned("/usr/bin/python3", &["-I", "-S", "-c", &script]);
    let supervisor = Supervisor::new(vec![tries.clone()], vec![Fence::process(), fence]);
    let answer = |fence, policy| {
        let spec = ChildSpec { policy, fence, ..organ(&tries, "a", 10_000, 1 << 20) };
        let mut lease = supervisor.start(&spec).expect("the pinned build starts");
        String::from_utf8(lease.step(b"go").expect("the script answers")).expect("a letter")
    };
    assert_eq!(answer(PROCESS_FENCE, ChildPolicy::Organ), "Y", "behind the process fence the script reaches the socket");
    assert_eq!(answer(LANDLOCK_FENCE, ChildPolicy::Guest), "N", "behind the Landlock fence it reaches none");
    drop(listener);
    std::fs::remove_file(&path).expect("the test's socket is removed");
}

/// The door of the process group: a process started behind the Landlock fence cannot leave its group (`setsid`
/// refused), so the kill of the group reaches it; behind the process fence it can.
#[test]
fn a_child_behind_the_landlock_fence_cannot_leave_its_process_group() {
    let Some(fence) = proved() else { return };
    let script = "import os, sys\nsys.stdin.buffer.read(7)\npid = os.fork()\nif pid == 0:\n    try:\n        os.setsid(); os._exit(0)\n    except OSError:\n        os._exit(1)\nr = b'Y' if os.waitpid(pid, 0)[1] == 0 else b'N'\nsys.stdout.buffer.write(b'\\x01\\x00\\x00\\x00\\x00' + r)\nsys.stdout.buffer.flush()\n";
    let tries = pinned("/usr/bin/python3", &["-I", "-S", "-c", script]);
    let supervisor = Supervisor::new(vec![tries.clone()], vec![Fence::process(), fence]);
    let answer = |fence, policy| {
        let spec = ChildSpec { policy, fence, ..organ(&tries, "a", 10_000, 1 << 20) };
        let mut lease = supervisor.start(&spec).expect("the pinned build starts");
        String::from_utf8(lease.step(b"go").expect("the script answers")).expect("a letter")
    };
    assert_eq!(answer(PROCESS_FENCE, ChildPolicy::Organ), "Y", "behind the process fence a process leaves the group");
    assert_eq!(answer(LANDLOCK_FENCE, ChildPolicy::Guest), "N", "behind the Landlock fence none does");
}
