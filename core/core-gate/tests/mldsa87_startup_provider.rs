//! Dedicated fresh-process integration test proving that reopening an existing vault whose
//! `machine.crypto.mldsa87_provider` is persisted as `"ml-dsa"` runs ONLY `RustCrypto`'s KAT and
//! NEVER executes `fastpq`'s C/assembly self-test, whereas opening a default vault runs `fastpq`'s
//! self-test.

use std::path::PathBuf;
use std::process::Command;

use core_base::register::Name;
use core_decls::setting::Value;
use core_gate::Gate;
use core_gate::commit::ReceiptJudged;
use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_gate::open::{OpenArgs, OpenRequest, Start, StoreAt};
use core_gate::types::{CallAnswer, CallId, CallReq, Ports, Receipt, Times};
use core_machine::{KEY_MLDSA87_PROVIDER, MLDSA87_PROVIDER_ML_DSA};
use core_pack_api::ActInput;
use core_rows::scope::Moment;
use core_secret::signing::{
    MlDsa87ProviderId, fastpq_kat_has_run, rustcrypto_kat_has_run, take_last_mldsa87_sign_provider,
    take_last_mldsa87_verify_provider,
};
use core_secret::{DualSuite, Keystore, SignatureVerdict};
use core_setting::SettingPlace;

const CHILD_ENV: &str = "ONEIRON_MLDSA87_STARTUP_REOPEN_DIR";

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn set_machine_setting(
    gate: &mut Gate,
    call_tag: &[u8],
    key: Name,
    value: Value,
    t: Times,
) -> Receipt {
    let call = CallId::of(&[call_tag]);
    let presented = gate
        .present_signing_key(call, t)
        .expect("owner key signs challenge");
    let slot = SlotValue {
        key,
        place: SettingPlace::Machine(gate.machine()),
        value,
    };
    let input = ActInput {
        args: postcard::to_allocvec(&slot).expect("encode slot"),
        ..Default::default()
    }
    .encode();
    match gate.call(
        CallReq {
            call,
            verb: SET,
            input,
            presented,
            for_whom: None,
            place: core_vault::log::log_place(),
        },
        t,
    ) {
        CallAnswer::Done { receipt, .. } => receipt,
        other => panic!("setting.set failed: {other:?}"),
    }
}

#[test]
fn reopening_ml_dsa_vault_never_runs_fastpq_kat() {
    if let Ok(root) = std::env::var(CHILD_ENV) {
        // Fresh child process: neither KAT has run yet.
        assert!(
            !fastpq_kat_has_run(),
            "fresh reopen process must start with fastpq KAT unexecuted"
        );
        assert!(
            !rustcrypto_kat_has_run(),
            "fresh reopen process must start with rustcrypto KAT unexecuted"
        );

        let root = PathBuf::from(root);
        let ks = Keystore::open(&root.join("keys")).expect("reopen keystore");
        let req = OpenRequest::from(OpenArgs {
            store: StoreAt::Folder(root.join("data")),
            keystore: ks,
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(2_000),
        });
        let mut gate = Gate::open_existing(req).expect("reopen existing ml-dsa vault");

        assert_eq!(
            gate.mldsa87_provider_status().serving,
            MlDsa87ProviderId::RustCrypto
        );
        assert_eq!(gate.mldsa87_provider_status().target, "ml-dsa-0.1.2");
        assert!(
            rustcrypto_kat_has_run(),
            "reopening an ml-dsa vault must run RustCrypto's KAT"
        );
        assert!(
            !fastpq_kat_has_run(),
            "reopening an ml-dsa vault must NEVER execute fastpq's self-test"
        );

        // Signing and verifying a receipt in the reopened ml-dsa vault stay purely on RustCrypto
        // and still never execute fastpq's self-test.
        let _ = take_last_mldsa87_sign_provider();
        let receipt = set_machine_setting(
            &mut gate,
            b"reopened ml-dsa commit",
            core_gate::tables::keys::COMPRESSION,
            Value::Bool(false),
            at(2_100),
        );
        assert_eq!(
            take_last_mldsa87_sign_provider(),
            Some(MlDsa87ProviderId::RustCrypto)
        );
        let _ = take_last_mldsa87_verify_provider();
        assert_eq!(
            gate.receipt_verdict(&receipt),
            ReceiptJudged::By(SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87))
        );
        assert_eq!(
            take_last_mldsa87_verify_provider(),
            Some(MlDsa87ProviderId::RustCrypto)
        );
        assert!(
            !fastpq_kat_has_run(),
            "fastpq self-test must remain unexecuted after signing & verifying under ml-dsa"
        );
        return;
    }

    // Parent process: opening a default vault runs fastpq's self-test.
    assert!(!fastpq_kat_has_run());
    let dir = tempfile::tempdir().expect("tempdir");
    let data = dir.path().join("data");
    let keys = dir.path().join("keys");
    let ks = Keystore::open(&keys).expect("open keystore");
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::Folder(data),
        keystore: ks,
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".into(),
        times: at(1_000),
    })
    .expect("open default vault");
    assert_eq!(
        gate.mldsa87_provider_status().serving,
        MlDsa87ProviderId::FastPq
    );
    assert!(
        fastpq_kat_has_run(),
        "opening a default vault must execute fastpq's self-test"
    );

    // Pin this machine's ML-DSA-87 signing key so reopening exercises ML-DSA-87 verification
    // during startup fold AND receipt verification, both strictly under RustCrypto.
    gate.state_this_machines_keys(at(1_200))
        .expect("pin machine signing key");

    // Persist `machine.crypto.mldsa87_provider = "ml-dsa"` and close the vault.
    let _ = set_machine_setting(
        &mut gate,
        b"persist ml-dsa setting",
        KEY_MLDSA87_PROVIDER,
        Value::Text(MLDSA87_PROVIDER_ML_DSA.into()),
        at(1_500),
    );
    assert_eq!(
        gate.mldsa87_provider_status().serving,
        MlDsa87ProviderId::RustCrypto
    );
    drop(gate);

    // Spawn a fresh child process of this exact test binary to reopen the persisted ml-dsa vault.
    let exe = std::env::current_exe().expect("current test binary");
    let out = Command::new(exe)
        .env(CHILD_ENV, dir.path())
        .args([
            "--exact",
            "reopening_ml_dsa_vault_never_runs_fastpq_kat",
            "--nocapture",
        ])
        .output()
        .expect("spawn fresh reopen child");
    assert!(
        out.status.success(),
        "fresh reopen child failed:
stdout:
{}
stderr:
{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
