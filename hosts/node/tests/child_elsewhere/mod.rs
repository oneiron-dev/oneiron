//! The supervisor on a system or processor that is neither Linux (`x86_64` / `aarch64`) nor macOS,
//! where it cannot hold to its word (no sealed copy, no close of the host's descriptors at the
//! exec, no group kill): every start is refused, and nothing runs. On macOS, Seatbelt confinement
//! (`hosts/home/tests/mac_seatbelt_and_failover.rs`) replaces this blanket refusal.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::ContentHash;
use host_node::child::{
    CHILD_NOT_STARTED, ChildBudget, ChildPolicy, ChildSpec, Fence, PROCESS_FENCE, PinnedBuild,
    Supervisor,
};
use std::time::Duration;

/// The door of a start elsewhere: a declared, pinned build behind the process fence is refused.
#[test]
fn a_start_on_a_system_the_supervisor_cannot_hold_is_refused() {
    let bytes = std::fs::read("/bin/cat").expect("this machine has the program");
    let cat = PinnedBuild {
        hash: ContentHash::of(&bytes),
        program: "/bin/cat".into(),
        args: Vec::new(),
    };
    let budget = ChildBudget {
        step: Duration::from_secs(1),
        answer_bytes: 1,
        frame_bytes: 1,
        memory_bytes: 1 << 30,
        processes: 1,
        descriptors: 64,
        setting: Name::new("test.child_step_budget"),
    };
    let spec = ChildSpec {
        policy: ChildPolicy::Organ,
        build: cat.hash,
        fence: PROCESS_FENCE,
        grant: Id::of(Purpose::new("test.child"), &[]),
        budget,
    };
    let supervisor = Supervisor::new(vec![cat], vec![Fence::process()]);
    assert_eq!(
        supervisor.start(&spec).err().expect("refused").word,
        CHILD_NOT_STARTED
    );
    assert!(Fence::landlock_version().is_none());
}
