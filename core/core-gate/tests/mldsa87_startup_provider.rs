//! A fresh process isolates the providers' once-per-process known-answer tests.

use core_base::register::Name;
use core_decls::setting::Value;
use core_gate::commit::ReceiptJudged;
use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::{CallId, CallReq, Gate, Receipt, Times};
use core_machine::{KEY_MLDSA87_PROVIDER, MLDSA87_PROVIDER_ML_DSA};
use core_rows::scope::Moment;
use core_secret::signing::{
    MlDsa87ProviderId::{FastPq, RustCrypto},
    fastpq_kat_has_run, rustcrypto_kat_has_run, take_last_mldsa87_sign_provider,
    take_last_mldsa87_verify_provider,
};
use core_secret::{DualSuite, Keystore, SignatureVerdict};
use core_setting::SettingPlace;
use proofs_host::{done, log_place, openings::plain};
use std::path::Path;
use std::process::Command;

const CHILD_ENV: &str = "ONEIRON_MLDSA87_STARTUP_REOPEN_DIR";

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn args(dir: &Path, ms: u64) -> OpenArgs {
    let keys = Keystore::open(&dir.join("keys")).unwrap();
    OpenArgs::new(StoreAt::Folder(dir.join("data")), keys, at(ms))
        .start(Start::OwnersKey)
        .first_person("Ann")
}

fn set(gate: &mut Gate, key: Name, value: Value, ms: u64) -> Receipt {
    let call = CallId::of(&[key.as_str().as_bytes()]);
    let slot = SlotValue {
        key,
        place: SettingPlace::Machine(gate.machine()),
        value,
    };
    let req = CallReq {
        call,
        verb: SET,
        input: plain(&slot).encode(),
        presented: gate.present_signing_key(call, at(ms)).unwrap(),
        for_whom: None,
        place: log_place(),
    };
    done(gate.call(req, at(ms)), &SET).1
}

fn check_reopen(dir: &Path) {
    assert!(!fastpq_kat_has_run());
    assert!(!rustcrypto_kat_has_run());
    let mut gate = Gate::open_existing(args(dir, 2000).into()).unwrap();
    let status = gate.mldsa87_provider_status();
    assert_eq!(status.serving, RustCrypto);
    assert_eq!(status.target, "ml-dsa-0.1.2");
    assert!(rustcrypto_kat_has_run());
    assert!(!fastpq_kat_has_run());
    let _ = take_last_mldsa87_sign_provider();
    let receipt = set(
        &mut gate,
        core_gate::tables::keys::COMPRESSION,
        Value::Bool(false),
        2100,
    );
    assert_eq!(take_last_mldsa87_sign_provider(), Some(RustCrypto));
    let _ = take_last_mldsa87_verify_provider();
    assert_eq!(
        gate.receipt_verdict(&receipt),
        ReceiptJudged::By(SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87))
    );
    assert_eq!(take_last_mldsa87_verify_provider(), Some(RustCrypto));
    assert!(!fastpq_kat_has_run());
}

#[test]
fn reopening_ml_dsa_vault_never_runs_fastpq_kat() {
    if let Some(root) = std::env::var_os(CHILD_ENV) {
        return check_reopen(Path::new(&root));
    }
    assert!(!fastpq_kat_has_run());
    let dir = tempfile::tempdir().unwrap();
    let mut gate = args(dir.path(), 1000).open().unwrap();
    assert_eq!(gate.mldsa87_provider_status().serving, FastPq);
    assert!(fastpq_kat_has_run());
    gate.state_this_machines_keys(at(1200)).unwrap();
    set(
        &mut gate,
        KEY_MLDSA87_PROVIDER,
        Value::Text(MLDSA87_PROVIDER_ML_DSA.into()),
        1500,
    );
    assert_eq!(gate.mldsa87_provider_status().serving, RustCrypto);
    drop(gate);

    // This binary has only this test. Run the whole binary so renaming cannot skip the child.
    let child = Command::new(std::env::current_exe().unwrap())
        .env(CHILD_ENV, dir.path())
        .arg("--nocapture")
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "fresh-process reopen failed: {child:?}"
    );
}
