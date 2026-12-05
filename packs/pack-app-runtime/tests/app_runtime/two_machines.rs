//! HIGH 2 of the reading, on two machines of one vault (the delete that travels, landing 127): `app.state.clear` is a
//! body's plain Delete of each key, so a cleared key is gone on both machines after the exchange and no exchange
//! brings it back; the same key written again later stands on both. What a cleared key leaves behind is looked for
//! in EVERY stored row of both machines (`c-deletetravels-3`: a row that goes with the deleted kind, or is derived
//! from it, is not yet marked with a bare Delete).

use super::*;
use super::guest::{Script, artifact_with, vault_running};
use pack_app_runtime::forms::{AppResponse, StateCleared};
use std::sync::Arc;

/// The keys of the app's state rows stored on this machine.
fn state_keys(vault: &mut Vault) -> Vec<Vec<u8>> {
    rows_of_the_app(vault).into_iter().filter(|(_, row)| row.kind == kinds::STATE).map(|(key, _)| key.key).collect()
}

/// Every stored row of this machine, of any table, whose key or body holds `value`: its table and kind.
fn rows_holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    every_stored_row(vault).into_iter().filter(|(key, row)| holds(&key.key, value) || holds(&row.body, value)).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect()
}

/// Two machines of one vault holding an app whose guest wrote `count` = `marker-tern` (the value is the request's
/// path: it stands in no row of the tree), the state cleared on the first and the copies exchanged: the vaults, the
/// artifact and the cleared key's bytes.
fn cleared_on_two_machines() -> (Vault, Vault, RowKey, Vec<u8>) {
    let script = Arc::new(Script::default());
    let mut vault = vault_running(&script);
    let artifact = artifact_with(&mut vault, "write count {path}");
    let _: AppResponse = vault.owner(verbs::HANDLE, &AppRequest { path: "/marker-tern".into(), ..request(&artifact) }, home());
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    let count = [app_prefix(&artifact), b"/s/count".to_vec()].concat();
    assert_eq!(state_keys(&mut second), [count.clone()], "the second machine holds the state row");

    let cleared = vault.owner_answer(verbs::STATE_CLEAR, &AppNamed { artifact: artifact.clone() }, home());
    let CallAnswer::Done { output, .. } = cleared else { panic!("the Owner's clear is done: {cleared:?}") };
    assert_eq!(postcard::from_bytes::<StateCleared>(&output).map(|c| c.keys), Ok(1));
    // The second machine's one late copy of the row crosses the delete once and is refused by the first.
    vault.exchange_after_an_erase_with(&mut second);
    vault.exchange_with(&mut second);
    (vault, second, artifact, count)
}

#[test]
fn app_state_clear_on_one_machine_is_gone_on_both_after_the_exchange_none_comes_back_and_the_same_key_written_again_stands_on_both() {
    let (mut vault, mut second, artifact, count) = cleared_on_two_machines();
    assert_eq!((state_keys(&mut vault), state_keys(&mut second)), (Vec::new(), Vec::new()), "the clear travelled: the key is gone on both machines");
    second.exchange_with(&mut vault);
    assert_eq!((state_keys(&mut vault), state_keys(&mut second)), (Vec::new(), Vec::new()), "and no exchange brings it back");
    assert_eq!((rows_holding(&mut vault, b"marker-tern"), rows_holding(&mut second, b"marker-tern")), (Vec::new(), Vec::new()), "the cleared value stays in no row of either machine");

    let _: AppResponse = vault.owner(verbs::HANDLE, &AppRequest { path: "/again".into(), ..request(&artifact) }, home());
    vault.exchange_with(&mut second);
    assert_eq!((state_keys(&mut vault), state_keys(&mut second)), (vec![count.clone()], vec![count]), "the same key written again stands on both machines");
    assert_eq!(state(&mut vault, &artifact).into_iter().map(|seen| seen.value).collect::<Vec<_>>(), [b"again".to_vec()]);
}

/// MARKER of `c-deletetravels-3` (what a bare Delete does not yet mark): what a cleared key leaves behind, on each
/// machine, in EVERY stored row. Memory's own move takes the row's lineage with it (no `memory.lineage` row and no
/// row of the app's holds the key). The key's NAME (a name the guest chose) stays in the core's own records: the
/// Gate's receipt lines and its measurement, and Replica's delete mark (which keeps a deleted row's key until the
/// row's erase takes it). After the artifact's erase on the first machine the name still stands in the receipt line
/// and the delete mark: need APP-N2.
#[test]
fn marker_c_deletetravels_3_a_cleared_keys_name_stays_in_the_gates_receipt_lines_and_replicas_delete_mark_and_no_lineage_row() {
    let (mut vault, mut second, artifact, count) = cleared_on_two_machines();
    let kinds_holding = |vault: &mut Vault| rows_holding(vault, &count).into_iter().collect::<BTreeSet<String>>();
    let (here, there) = (kinds_holding(&mut vault), kinds_holding(&mut second));
    for held in here.iter().chain(&there) {
        assert!(!held.starts_with("memory.lineage") && !held.starts_with("app."), "the lineage and the app's rows went with the delete: {held}");
    }
    let named = |kinds: &[&str]| kinds.iter().map(|kind| format!("{kind} ({kind})")).collect::<BTreeSet<String>>();
    let first = named(&["gate.measurement", "gate.receipt_line", "replica.delete_mark"]);
    let other = named(&["gate.receipt_line", "gate.receipt_line_here", "replica.delete_mark"]);
    assert_eq!((here, there), (first, other), "the cleared key's name stays in the core's records on each machine");
    vault.erase(&artifact, home());
    // NEED APP-N2: the artifact's erase reaches no row deleted before it, so the deleted key's name stays in the
    // receipt line and the delete mark. When the core takes them with the erase of the source, this line turns.
    assert_eq!(kinds_holding(&mut vault), named(&["gate.receipt_line", "replica.delete_mark"]), "what holds the cleared key's name after the artifact's erase (APP-N2)");
}
