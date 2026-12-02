//! A tuning run through the real `gpu-jobs`: one order, local only, and a run that waits while no GPU of the vault
//! is ready.

use super::{place, rows_in, runtime};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_gpu_jobs::forms::{DeviceClaim, OrderRow, Request, Sharing, WorkloadPin, WorkloadRef};
use pack_personal_asr::forms::{RunRef, RunSeen, TuneAsked};
use pack_personal_asr::rows::RunEnd;
use pack_personal_asr::{keys, verbs};
use proofs_host::{Build, Vault, done};

/// The vault of `super::installed` with `gpu-jobs` installed as well.
fn with_gpu_jobs() -> Vault {
    let build = Build::default()
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(pack_personal_asr::declaration(), pack_personal_asr::body())
        .with_pack(runtime::declaration(), runtime::body())
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body());
    let mut vault = Vault::open(build);
    for d in [pack_model_routing::declaration(), pack_personal_asr::declaration(), runtime::declaration(), pack_gpu_jobs::declaration()] {
        vault.install(&d);
    }
    vault
}

/// The trainer's workload, pinned by the Owner at `gpu-jobs`; it names the one output the settle brings home.
fn trainer() -> WorkloadPin {
    let device = DeviceClaim { kind: Name::new("gpu"), count: 1, memory_mib: 8_000, features: Vec::new(), sharing: Sharing::Exclusive };
    let request = Request { threads: 2, memory_mib: 4_000, disk_mib: 1_000, devices: vec![device], tools: Vec::new(), whole_machine: false };
    WorkloadPin { spec: b"a stand-in trainer".to_vec(), scope_form: Name::new("train.scope.trainer"), args: Vec::new(), request, network: Name::new("none"), require: Vec::new(), outputs: vec!["adapter".into()], retry_safe: true, resumable: false }
}

#[test]
fn s4_a_tuning_run_places_one_order_local_only_and_with_no_gpu_of_the_vault_ready_it_waits_and_says_so() {
    let mut vault = with_gpu_jobs();
    let WorkloadRef { workload } = vault.owner(Name::new("gpu.workload.pin"), &trainer(), place());
    let hex: String = workload.to_stored().iter().map(|b| format!("{b:02x}")).collect();
    done(vault.set(None, keys::TUNE_WORKLOAD, Value::Text(hex)), &super::SET);
    done(vault.set(None, keys::BASE, Value::Text(runtime::BASE.into())), &super::SET);
    let asked: TuneAsked = vault.owner(verbs::TUNE, &(), place());
    assert!(matches!(asked.end, RunEnd::Waits { .. }), "{:?}", asked.end);
    // One order at gpu-jobs, which never rents a box: it runs on a machine of the vault or waits.
    let orders = rows_in(&mut vault, &Name::new("gpu.order"));
    assert_eq!(orders.len(), 1, "one order");
    let order: OrderRow = orders[0].1.read_in_form().expect("an order row reads");
    assert_eq!((order.rent_from, order.workload, order.output_to), (None, workload, Some(asked.run)));
    // The run's row names the order; with no machine of the vault offering a GPU it still waits after the jobs ran.
    vault.tick_after(3_600_000);
    vault.ticks(4);
    let seen: RunSeen = vault.owner(verbs::RUN_READ, &RunRef { run: asked.run }, place());
    assert_eq!(seen.order, asked.order);
    assert!(matches!(&seen.end, RunEnd::Waits { blocked } if !blocked.is_empty()), "it says what it waits for: {:?}", seen.end);
    assert_eq!(rows_in(&mut vault, &Name::new("gpu.order")).len(), 1, "the jobs placed no second order");
}
