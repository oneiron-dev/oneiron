//! The supervisor on a system or processor that is neither Linux (`x86_64` / `aarch64`) nor macOS,
//! where it cannot hold to its word (no sealed copy, no close of the host's descriptors at the
//! exec, no group kill): every start is refused, and nothing runs. On macOS, Seatbelt confinement
//! (`hosts/home/tests/mac_seatbelt_and_failover.rs`) replaces this blanket refusal.

#[path = "../child/spec.rs"]
mod spec;
use host_node::child::{CHILD_NOT_STARTED, Fence, Supervisor};

#[test]
fn a_start_on_a_system_the_supervisor_cannot_hold_is_refused() {
    let cat = spec::pinned("/bin/cat", &[]);
    let mut spec = spec::organ(&cat, 1000, 1);
    spec.budget.frame_bytes = 1;
    spec.budget.processes = 1;
    let supervisor = Supervisor::new(vec![cat], vec![Fence::process()]);
    assert_eq!(
        supervisor.start(&spec).err().expect("refused").word,
        CHILD_NOT_STARTED
    );
    assert!(Fence::landlock_version().is_none());
}
