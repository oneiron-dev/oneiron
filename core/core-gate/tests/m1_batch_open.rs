//! An unsuccessful first open must not turn a later owner-key open into a successful rootless one.
use core_base::fingerprint::{Id, Purpose};
use core_gate::Times;
use core_gate::open::{OpenArgs, RecoveryRoot, Start, StoreAt};
use core_rows::scope::Moment;
use core_secret::{KeyHandle, Keystore};

#[test]
fn retry_after_root_setup_error_never_reports_success_without_a_root() {
    let dir = tempfile::tempdir().unwrap();
    let opening = || OpenArgs::new(
        StoreAt::Folder(dir.path().join("vault")),
        Keystore::open(&dir.path().join("keys")).expect("fixture"),
        Times { authority: Moment(1000), recording: Moment(1000) },
    ).start(Start::OwnersKey).first_person("Anne");
    let unavailable = KeyHandle(Id::of(Purpose::new("test.missing"), &[b"not enrolled"]));
    let first = opening().recovery_root(RecoveryRoot::Held { root: unavailable, second: unavailable }).open();
    assert!(first.is_err(), "unavailable fixture key must prevent the rooting commit");
    // Either complete setup, or tell the operator that setup is still incomplete.
    if let Ok(gate) = opening().open() {
        let report = gate.open_report().unwrap();
        assert!(report.rooted && report.vault.is_some(), "owner-key reopen succeeded without a rooted vault");
    }
}
