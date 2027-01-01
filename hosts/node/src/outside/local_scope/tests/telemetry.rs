use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};

#[test]
fn local_scope_describe_reports_warm_cache_entries_and_drain_state() {
    let machine = proofs_host::Machine::new();
    let (port, _) = scope_on(machine.folder(), two_cards());
    let state = &port.scope.state;
    let cache = state.join("cache");
    ensure_protected_dir(&cache).unwrap();
    fs::write(cache.join("weights"), b"model").unwrap();
    symlink(cache.join("weights"), cache.join("alias")).unwrap();
    let hash = BlobHash::of(b"checkpoint");
    let kept = training::kept_at(state, &hash);
    ensure_protected_dir(kept.parent().unwrap()).unwrap();
    fs::write(&kept, b"checkpoint").unwrap();
    fs::set_permissions(&kept, fs::Permissions::from_mode(0o444)).unwrap();

    let open = offer_of(&port);
    assert!(open.ready);
    assert_eq!(open.drained_since, None);
    assert_eq!(open.warm, [hash.to_hex(), "weights".into()]);

    let marker = state.join("drained_since");
    fs::write(&marker, "731\n").unwrap();
    fs::remove_file(cache.join("weights")).unwrap();
    let drained = offer_of(&port);
    assert!(!drained.ready);
    assert_eq!(drained.drained_since, Some(Moment(731)));
    assert_eq!(drained.warm, [hash.to_hex()]);

    fs::write(&marker, "not a time").unwrap();
    assert!(!offer_of(&port).ready);
    fs::remove_file(marker).unwrap();
    let resumed = offer_of(&port);
    assert!(resumed.ready);
    assert_eq!(resumed.drained_since, None);

    port.lock_runtime().as_mut().unwrap().facts.execution_on = false;
    assert!(!offer_of(&port).ready);
}

#[test]
fn a_pause_or_lost_room_authority_bars_the_launch_not_the_machine() {
    let machine = proofs_host::Machine::new();
    let (port, unit) = scope_on(machine.folder(), two_cards());
    let key = tid("placed");
    let try_launch = |resumed, in_room| {
        {
            let mut guard = port.lock_runtime();
            let facts = &mut guard.as_mut().unwrap().facts;
            facts.k1_resumed = resumed;
            facts.room_valid = in_room;
        }
        assert!(offer_of(&port).ready);
        launch(&port, key, &[])
    };
    for result in [try_launch(false, true), try_launch(true, false)] {
        assert!(matches!(result, SendOutcome::Failed { .. }));
    }
    assert!(unit.launches().is_empty());
    let started: ScopeState = answered(try_launch(true, true));
    assert!(matches!(started, ScopeState::Running { .. }));
    assert_eq!(unit.launches().len(), 1);
}

#[test]
fn an_inherited_descriptor_does_not_extend_a_returned_cuda_lease() {
    let machine = proofs_host::Machine::new();
    let (port, _) = scope_on(machine.folder(), two_cards());
    let journal =
        Journal::open(&machine.folder().join("journal"), MachineId(tid("machine"))).unwrap();
    let lease = CudaLease(journal.lease_cuda().unwrap());
    // A descriptor like the one a concurrent fork inherits before its exec.
    let inherited = lease.0.try_clone().unwrap();
    assert!(offer_of(&port).devices.is_empty());
    drop(lease);
    assert_eq!(offer_of(&port).devices.len(), 2);
    drop(inherited);
}
