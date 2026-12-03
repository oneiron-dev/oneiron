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
use pack_rented_machine_providers::gce::{PACK, wire, words};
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

/// Sentence 1 with a real order waiting: with the classes empty, the offerer's rent of a box for it is refused and
/// no request leaves for the provider.
#[test]
fn with_the_classes_empty_and_a_real_order_waiting_no_request_leaves_for_the_provider() {
    let mut vault = Vault::with_the_real_offerer();
    vault.connect();
    let (order, line) = an_order_waiting(&mut vault);
    let rent = RentArgs { order, n: 1, provider: PACK, account: Vault::account(), class: String::new(), region: String::new() };
    let frame = ActInput { payer: Some(line.0), amount: Some(1), args: postcard::to_allocvec(&rent).expect("plain data"), ..ActInput::default() };
    let refusal = proofs_host::refused(vault.owner_frame(gpu_verbs::BOX_RENT, frame, home()));
    assert_eq!(refusal.word, words::NO_SUCH_CLASS, "the offerer's rent is refused with this pack's word: {}", refusal.why);
    vault.ticks(3);
    assert_eq!(vault.compute_requests(), Vec::<String>::new(), "no request left for the provider");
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

/// Sentence 4 and the port's label, against the REAL offerer: the sweep job lists the boxes under the vault's tag and
/// reports them by `gpu.rent.report` with each box's `key_label` exactly as written; a stray under our tag that no
/// box row knows is shown to the Owner as unknown, another vault's box is not reported, and nothing is deleted.
#[test]
fn the_sweep_reports_a_stray_under_the_vaults_tag_to_the_real_offerer_and_deletes_nothing() {
    use pack_gpu_jobs::forms::UnknownBoxSeen;
    let mut vault = Vault::with_the_real_offerer();
    vault.connect();
    an_order_waiting(&mut vault);
    let tag = wire::account_tag(&home().world, &Vault::account());
    let stray = a_key("a key no order holds");
    vault.far.lock().unwrap().holds("oneiron-stray-1", serde_json::json!({ wire::VAULT_LABEL: tag, wire::KEY_LABEL: wire::key_label(&stray) }));
    vault.far.lock().unwrap().holds("oneiron-other-vault-1", serde_json::json!({ wire::VAULT_LABEL: "0000000000000000000000000000000000000000" }));
    for _ in 0..2 {
        vault.tick_after(601_000);
    }
    let unknown: Vec<UnknownBoxSeen> = vault.owner(gpu_verbs::UNKNOWN_BOX_LIST, &(), home());
    let shown: Vec<(String, String)> = unknown.iter().map(|seen| (seen.row.resource.clone(), seen.row.key_label.clone())).collect();
    assert_eq!(shown, vec![(format!("{ZONE}/oneiron-stray-1"), pack_gpu_jobs::forms::key_label(stray))], "the stray, by the port's label; not another vault's box");
    let far = vault.far.lock().unwrap();
    assert_eq!((far.deletes, far.instances.len()), (0, 2), "the sweep deletes nothing");
}

/// The reading's MED body.rs:473: one account whose listing is refused (here: a login connected with no binding for
/// the sweep's purpose) stops no other. The sweep answers which account it could not sweep and the refusal's word,
/// and the vault's own account (named for the Owner's line in `gpu.rent.accounts`) is listed and reported to the REAL offerer, which shows its stray as unknown.
#[test]
fn an_account_the_sweep_cannot_list_stops_no_other_and_is_named() {
    use pack_gpu_jobs::forms::UnknownBoxSeen;
    use pack_rented_machine_providers::gce::{forms::NotSwept, verbs};
    let mut vault = Vault::with_the_real_offerer();
    vault.connect();
    an_order_waiting(&mut vault);
    // An account scanned BEFORE the vault's own, so a sweep that stopped at it would never reach the other.
    let first = (2..).map(|n| format!("example-project-{n}")).find(|p| pack_rented_machine_providers::gce::body::account_id(p).as_bytes() < Vault::account().as_bytes()).expect("a project id");
    let unswept = vault.connect_bound(&first, &[]).account;
    let tag = wire::account_tag(&home().world, &Vault::account());
    vault.far.lock().unwrap().holds("oneiron-stray-1", serde_json::json!({ wire::VAULT_LABEL: tag, wire::KEY_LABEL: wire::key_label(&a_key("a key no order holds")) }));
    for _ in 0..2 {
        vault.tick_after(601_000);
    }
    let unknown: Vec<UnknownBoxSeen> = vault.owner(gpu_verbs::UNKNOWN_BOX_LIST, &(), home());
    assert_eq!(unknown.iter().map(|seen| seen.row.resource.clone()).collect::<Vec<_>>(), vec![format!("{ZONE}/oneiron-stray-1")], "the sweep job went on past the refused account: the next was listed and reported");
    // The same verb called by the Owner answers which account it could not sweep and why (its report is refused too:
    // gpu-jobs hears a report only in the provider's own act).
    let missed: Vec<NotSwept> = vault.owner(verbs::BOX_SWEEP, &(), home());
    let unswept_word = missed.iter().find(|m| m.account == unswept).map(|m| m.word.to_string());
    assert_eq!(unswept_word.as_deref(), Some("secret.binding_not_on_record"), "the account by its id and the refusal's word: {missed:?}");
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

/// The twin: a let-go that names a box WITHOUT the vault's tag (here the stray's tag was taken off at the provider
/// after the sweep showed it) sends nothing and says so with this pack's word; the box stands.
#[test]
fn a_let_go_that_names_a_box_without_the_vaults_tag_sends_nothing_and_says_so() {
    use pack_gpu_jobs::forms::BoxRef;
    let mut vault = Vault::with_the_real_offerer();
    let stray = a_stray_shown(&mut vault);
    vault.far.lock().unwrap().holds("oneiron-stray-1", serde_json::json!({ wire::VAULT_LABEL: "0000000000000000000000000000000000000000" }));
    let refusal = proofs_host::refused(vault.owner_answer(gpu_verbs::UNKNOWN_BOX_LET_GO, &BoxRef { box_id: stray.unknown }, home()));
    assert_eq!(refusal.word, words::UNKNOWN_BOX, "the let-go is refused with the word: {}", refusal.why);
    vault.ticks(3);
    assert_eq!(vault.compute_requests().iter().filter(|r| r.starts_with("DELETE")).count(), 0, "no delete left");
    assert!(vault.far.lock().unwrap().instances.contains_key("oneiron-stray-1"), "the box stands");
}

/// The reading's MED gate.rs:325, the path it spells with the REAL loop ticking: a rent whose create the core holds
/// (no hold, G103) and whose word has not come when the loop passes the window; the Owner's write-off after its
/// wait (lost, its let-go owed); the box then stands at the provider under the key's name and labels; the sweep's
/// report reads it as landed, and the placing loop sends the owed Down, which asks the Owner (an outbound send of a
/// job) and leaves on his confirm. GCE fails that delete: the refused Down writes nothing, and the box stays lost
/// with its let-go owed and the word on its create "sent". The SECOND Down then leaves through the same door: the
/// loop's next pass past the wait of `gpu.rent.down_again_after_ms` sends it, it asks the Owner again, leaves on his
/// confirm and GCE takes it (a request held for an ask writes no row of the box when it leaves: the row stays lost
/// with the let-go owed and no request counted); the loop's next pass, whose look-up says gone, writes the box gone and
/// sends nothing more. GCE saw exactly two deletes.
#[test]
fn the_real_placing_loop_sends_the_owed_down_of_a_written_off_box_that_landed() {
    use pack_gpu_jobs::forms::{BoxRef, BoxState};
    let mut vault = Vault::with_the_real_offerer();
    vault.connect();
    vault.offer(true);
    let (order, line) = an_order_waiting(&mut vault);
    let rent = RentArgs { order, n: 1, provider: PACK, account: Vault::account(), class: String::new(), region: String::new() };
    let quoted: BoxQuote = vault.owner(gpu_verbs::BOX_QUOTE, &rent, home());
    let frame = ActInput { payer: Some(line.0), amount: Some(quoted.amount), args: postcard::to_allocvec(&rent).expect("plain data"), ..ActInput::default() };
    let rented: BoxOutcome = proofs_host::decode(&proofs_host::done(vault.owner_frame(gpu_verbs::BOX_RENT, frame, home()), &gpu_verbs::BOX_RENT).0);
    let the_box = |vault: &mut Vault| -> BoxRow {
        let row = vault.stored_rows().iter().filter(|(key, _)| key.table == pack_gpu_jobs::kinds::BOX).find_map(|(_, row)| row.read_in_form::<BoxRow>().ok()).expect("the box row");
        vault.reopen();
        row
    };
    // One pass past the window and past the write-off's wait, before the word on the create comes.
    vault.tick_after(3_601_000);
    let silent = the_box(&mut vault);
    assert_eq!((silent.state, silent.up_told), (BoxState::UpNotTold, None), "silent past the window");
    let _: BoxOutcome = vault.owner(gpu_verbs::BOX_WRITE_OFF, &BoxRef { box_id: rented.box_id }, home());
    vault.ticks(3);
    // The create landed after all: the box stands under the key's name and labels, and GCE fails the first delete.
    {
        let mut far = vault.far.lock().unwrap();
        far.holds_ours(&rented.box_id);
        far.fail_deletes = 1;
    }
    // Two passes of the loop and the sweep; the delete the loop sends asks the Owner, and he confirms it.
    for _ in 0..2 {
        vault.tick_after(601_000);
        let (_, refused) = vault.confirm_every_open_ask();
        assert!(refused.is_empty(), "{refused:?}");
    }
    let deletes = |vault: &Vault| -> Vec<String> { vault.compute_requests().into_iter().filter(|r| r.starts_with("DELETE")).collect() };
    let first = deletes(&vault);
    assert_eq!(first.len(), 1, "one Down left: {first:?}");
    assert!(first[0].contains(&wire::box_name(&rented.box_id)), "the owed Down left for the box's name: {first:?}");
    assert_eq!(vault.far.lock().unwrap().instances.len(), 1, "GCE failed that delete: the box stands");
    // The refused Down wrote nothing: the box stays lost, its let-go still owed, the word on its create "sent".
    let failed = the_box(&mut vault);
    assert_eq!((failed.state, failed.let_go_owed, failed.up_told), (BoxState::Lost, true, Some(true)), "the box after the failed Down: {failed:?}");
    // The loop's next passes, each past the wait of `gpu.rent.down_again_after_ms`: the owed Down is sent again through
    // the same door, asks the Owner again and leaves on his confirm; GCE takes it.
    for _ in 0..2 {
        vault.tick_after(601_000);
        let (_, refused) = vault.confirm_every_open_ask();
        assert!(refused.is_empty(), "{refused:?}");
        if deletes(&vault).len() > 1 {
            break;
        }
    }
    let both = deletes(&vault);
    assert_eq!(both.len(), 2, "exactly one more Down reached GCE: {both:?}");
    assert!(both[1].contains(&wire::box_name(&rented.box_id)), "the second Down names the box: {both:?}");
    assert!(vault.far.lock().unwrap().instances.is_empty(), "GCE took the second delete: the box is gone at GCE");
    // The second Down left on the Owner's confirm of a held request: that writes no row of the box.
    let taken = the_box(&mut vault);
    assert_eq!((taken.state, taken.let_go_owed, taken.downs), (BoxState::Lost, true, 0), "the box after the second Down: {taken:?}");
    // The next passes: the look-up says gone, the box is written gone, and no third Down leaves.
    for _ in 0..2 {
        vault.tick_after(601_000);
        let (_, refused) = vault.confirm_every_open_ask();
        assert!(refused.is_empty(), "{refused:?}");
    }
    assert_eq!(the_box(&mut vault).state, BoxState::Gone, "the look-up said gone");
    assert_eq!(deletes(&vault).len(), 2, "GCE saw exactly two Downs");
}
