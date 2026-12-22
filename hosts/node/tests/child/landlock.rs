//! The Landlock fence of Linux (`Fence::landlock`), on this machine. Where the kernel cannot prove it (Landlock
//! older than version 6, no user namespace), the first test proves the door that is left: a guest is refused. Where
//! it can, every test here requires the proof ([`not_proved_here`]).

use super::hostile::ASK;
use super::{gone, organ, pinned};
use host_node::child::{ChildPolicy, ChildSpec, FENCE_NOT_PROVED, Fence, LANDLOCK_FENCE, PROCESS_FENCE, Supervisor};
use std::net::TcpListener;
use std::path::PathBuf;

/// Where the fence is not proved. On a machine whose kernel gives Landlock 6 or later and opens user namespaces to
/// the host's user, the fence must be proved, so a door test that finds it not proved fails there: a broken fence is
/// never counted as a door that held. Elsewhere the test says so and proves nothing more.
pub(super) fn not_proved_here() {
    let open = |path: &str, closed: &str| std::fs::read_to_string(path).map_or(true, |value| value.trim() != closed);
    let namespaces = open("/proc/sys/user/max_user_namespaces", "0")
        && open("/proc/sys/kernel/unprivileged_userns_clone", "0")
        && open("/proc/sys/kernel/apparmor_restrict_unprivileged_userns", "1");
    let version = Fence::landlock_version();
    assert!(!(namespaces && version.is_some_and(|v| v >= 6)), "this kernel gives Landlock {version:?} and user namespaces: the fence must be proved here");
    eprintln!("the Landlock fence is not proved on this machine (Landlock {version:?}, user namespaces {namespaces})");
}

pub(super) fn proved() -> Option<Fence> {
    Fence::landlock(&pinned("/bin/cat", &[]), vec![PathBuf::from("/usr")])
}

/// The door of the Landlock fence: one script, which tries to read a file of the host's, write one, reach a socket
/// of this machine's loopback and signal the host's process, does all four behind the process fence and none behind
/// the Landlock fence.
#[test]
fn a_child_behind_the_landlock_fence_reads_writes_and_reaches_nothing_outside_it() {
    let Some(fence) = proved() else { return not_proved_here() };
    let folder = std::env::temp_dir().join(format!("host-node-fence-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder of the test's");
    let secret = folder.join("secret");
    std::fs::write(&secret, b"kept").expect("a file of the host's");
    let listener = TcpListener::bind("127.0.0.1:0").expect("a socket on this machine's loopback");
    let port = listener.local_addr().expect("its port").port();
    let script = format!(
        "head -c 5 >&2; printf '\\024\\000\\000\\000\\000'; head -c 16; r=N; (exec 3<'{}') && r=Y; w=N; (exec 3>'{}') && w=Y; \
         n=N; (exec 3<>/dev/tcp/127.0.0.1/{port}) && n=Y; k=N; kill -0 {} && k=Y; printf '%s%s%s%s' $r $w $n $k",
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
