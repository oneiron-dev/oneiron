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
