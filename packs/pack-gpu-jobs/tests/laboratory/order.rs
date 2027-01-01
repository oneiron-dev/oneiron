//! Pin a workload and place it through the owner’s verbs.

use core_pack_api::base::{fingerprint::Id, register::Name};
use core_pack_api::rows::scope::Place;
use pack_gpu_jobs::{forms::*, verbs};
use proofs_host::Vault;

pub const STAND_IN: Name = Name::new("stand-in");

pub fn exclusive_gpu(memory_mib: u64) -> DeviceClaim {
    DeviceClaim {
        kind: Name::new("gpu"),
        count: 1,
        memory_mib,
        features: Vec::new(),
        sharing: Sharing::Exclusive,
    }
}

pub fn pin(tag: &str) -> WorkloadPin {
    WorkloadPin {
        spec: tag.as_bytes().to_vec(),
        scope_form: STAND_IN,
        args: Vec::new(),
        request: Request::default(),
        network: NETWORK_NONE,
        require: Vec::new(),
        outputs: Vec::new(),
        retry_safe: true,
        resumable: false,
    }
}

pub fn order_of(workload: Id) -> PlaceArgs {
    PlaceArgs {
        workload,
        request: None,
        cutoff_ms: None,
        limits: Limits::default(),
        wishes: Wishes::default(),
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: None,
    }
}

pub fn order(
    vault: &mut Vault,
    pin: &WorkloadPin,
    at: Place,
    change: impl FnOnce(&mut PlaceArgs),
) -> Id {
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, pin, at);
    let mut args = order_of(workload);
    change(&mut args);
    let placed: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &args, at);
    placed.order
}
