//! The sentences that need the REAL offerer of `gpu.rent` (pack-gpu-jobs, landed) in the vault, with a real order
//! waiting on the Owner's cash line: install, call and tick only.

use crate::stand_in::*;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::forms::{BoxOutcome, BoxQuote, BoxRow, Limits, NETWORK_NONE, OrderClass, OrderOutcome, PlaceArgs, RentArgs, Request, Wait, Wishes, WorkloadPin, WorkloadRef};
use pack_gpu_jobs::{keys as gpu_keys, verbs as gpu_verbs};
use pack_rented_machine_providers::gce::{PACK, wire};
use std::collections::BTreeMap;

/// The Owner's cash line, a pinned workload and one order of it that may rent from the line; the account named
/// for the line in `gpu.rent.accounts`. The order and the line.
fn an_order_waiting(vault: &mut Vault) -> (Id, LineId) {
    let payer = vault.owner_person();
    let spec = LineSpec { payer: payer.0, unit: Unit::new(UnitClass::Cash, UNIT_OF_PAYER), place: home(), issuer: None };
    let line: LineId = vault.owner(Name::new("line.open"), &spec, core_vault::log::log_place());
    let request = Request { threads: 4, memory_mib: 8_000, disk_mib: 1_000, ..Request::default() };
    let pin = WorkloadPin { spec: b"the workload's own text".to_vec(), scope_form: Name::new("rented.gce.test_scope_form"), args: Vec::new(), request, network: NETWORK_NONE, require: Vec::new(), outputs: vec!["model.bin".into()], retry_safe: true, resumable: false };
    let WorkloadRef { workload } = vault.owner(gpu_verbs::WORKLOAD_PIN, &pin, home());
    let args = PlaceArgs { workload, request: None, cutoff_ms: Some(600_000), limits: Limits::default(), wishes: Wishes::default(), class: OrderClass::Normal, wait: Wait::Open, retry_on: Vec::new(), rent_from: Some(line.0), after: None, output_to: None };
    let order: OrderOutcome = vault.owner(gpu_verbs::ORDER_PLACE, &args, home());
    let entry = format!("{PACK}/{}", Vault::account().to_hex());
    let answer = vault.set(None, gpu_keys::RENT_ACCOUNTS, Value::Map(BTreeMap::from([(entry, Value::List(vec![Value::Text(line.0.to_hex())]))])));
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
    (order.order, line)
}

/// The word on a create, told to the REAL offerer: the rent of a box for a real order reaches this pack's Up, which
/// journals the create; the core holds the paid create without a hold (G103/MW-1) and tells it refused before it
/// left, and the offerer hears `gpu.rent.up_told` and writes its box gone. No request left for the provider.
#[test]
fn the_real_offerer_hears_the_word_on_a_create_and_no_request_leaves_without_a_hold() {
    let mut vault = Vault::with_the_real_offerer();
    vault.connect();
    vault.offer(true);
    let (order, line) = an_order_waiting(&mut vault);
    let rent = RentArgs { order, n: 1, provider: PACK, account: Vault::account(), class: String::new(), region: String::new() };
    let quoted: BoxQuote = vault.owner(gpu_verbs::BOX_QUOTE, &rent, home());
    let frame = ActInput { payer: Some(line.0), amount: Some(quoted.amount), args: postcard::to_allocvec(&rent).expect("plain data"), ..ActInput::default() };
    let rented: BoxOutcome = proofs_host::decode(&proofs_host::done(vault.owner_frame(gpu_verbs::BOX_RENT, frame, home()), &gpu_verbs::BOX_RENT).0);
    vault.ticks(3);
    let boxes: Vec<BoxRow> = vault.stored_rows().iter().filter(|(key, _)| key.table == pack_gpu_jobs::kinds::BOX).filter_map(|(_, row)| row.read_in_form::<BoxRow>().ok()).collect();
    vault.reopen();
    assert_eq!(boxes.len(), 1, "one box row at the offerer: {boxes:?}");
    assert_eq!((boxes[0].provider.clone(), boxes[0].up_told), (PACK, Some(false)), "the offerer heard this pack's word on the create of box {:?}", rented.box_id);
    assert_eq!(vault.compute_requests().iter().filter(|r| r.starts_with("POST")).count(), 0, "no create left without a hold");
}

/// A stray under the vault's tag, shown to the Owner by the sweep and by the REAL offerer as unknown.
fn a_stray_shown(vault: &mut Vault) -> pack_gpu_jobs::forms::UnknownBoxSeen {
    vault.connect();
    an_order_waiting(vault);
    let tag = wire::account_tag(&home().world, &Vault::account());
    vault.far.lock().unwrap().holds("oneiron-stray-1", serde_json::json!({ wire::VAULT_LABEL: tag, wire::KEY_LABEL: wire::key_label(&a_key("a key no order holds")) }));
    for _ in 0..2 {
        vault.tick_after(601_000);
    }
    let unknown: Vec<pack_gpu_jobs::forms::UnknownBoxSeen> = vault.owner(gpu_verbs::UNKNOWN_BOX_LIST, &(), home());
    assert_eq!(unknown.len(), 1, "the sweep showed the stray: {unknown:?}");
    unknown.into_iter().next().expect("one")
}

/// The reading's HIGH body.rs:333 (the lead's ruling): the Owner's let-go of a box no key knows (gpu-jobs'
/// `gpu.unknown_box.let_go`, which hands the box's `zone/name`) takes THAT box down, since this account's listing
/// under the vault's tag shows it: ONE delete leaves for that name, and the next sweep no longer shows the box.
#[test]
fn the_owners_let_go_of_a_stray_under_the_vaults_tag_deletes_it_and_the_next_sweep_no_longer_shows_it() {
    use pack_gpu_jobs::forms::{BoxRef, UnknownBoxRow, UnknownBoxState};
    let mut vault = Vault::with_the_real_offerer();
    let stray = a_stray_shown(&mut vault);
    let _: UnknownBoxRow = vault.owner(gpu_verbs::UNKNOWN_BOX_LET_GO, &BoxRef { box_id: stray.unknown }, home());
    vault.ticks(3);
    let deletes: Vec<String> = vault.compute_requests().into_iter().filter(|r| r.starts_with("DELETE")).collect();
    assert_eq!(deletes.len(), 1, "one delete left: {deletes:?}");
    assert!(deletes[0].contains("oneiron-stray-1"), "for the stray's name: {deletes:?}");
    assert!(!vault.far.lock().unwrap().instances.contains_key("oneiron-stray-1"), "the stray is gone at the provider");
    for _ in 0..2 {
        vault.tick_after(601_000);
    }
    let unknown: Vec<pack_gpu_jobs::forms::UnknownBoxSeen> = vault.owner(gpu_verbs::UNKNOWN_BOX_LIST, &(), home());
    assert!(unknown.iter().all(|seen| seen.row.state == UnknownBoxState::Gone), "the next sweep no longer shows it: {unknown:?}");
}
