//! Need CAL-N1 (the Owner's ruling of 2 Dec 2026: a connected calendar syncs by default), through the Gate in a
//! rooted vault: a fact the library imports from a page waits for a person's look, unless the Owner himself set the
//! library's import Setting `true` at that page. A page he did not admit still waits, and a member cannot set the
//! key.

use super::library::{self, FactArgs, KEY_IMPORT_SETTLES, PageArgs, TopicArgs, kinds, verbs};
use super::memory_from_a_body::{elsewhere, vault};
use super::home;
use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET, SET_AT_ROW};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Reach, pack_holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{ApprovalState, ClaimBody, ClaimId, EntityId, RecordId, claim_key, record_key};
use proofs_host::calling_pack::{self, Called, calling};
use proofs_host::{Build, Vault, done, refused, setting_key_power};

fn approval(vault: &mut Vault, topic: Id, fact: Id) -> ApprovalState {
    let rows = vault.stored_rows();
    vault.reopen();
    let key = claim_key(EntityId(topic), ClaimId(fact));
    rows.into_iter().find(|(at, _)| *at == key).and_then(|(_, row)| row.read::<ClaimBody>()).expect("the claim is stored").approval
}

fn admit(page: Id) -> RowSlotValue {
    RowSlotValue { at: RowSlot { key: KEY_IMPORT_SETTLES, kind: kinds::PAGE, row: record_key(RecordId(page)), person: None }, value: Value::Bool(true) }
}

/// Need CAL-N1, the Owner's ruling that the admission travels with the vault (he connects once; the import may run on
/// any of his machines): he admits a page on one machine, and a fact imported from that page on his OTHER machine
/// lands settled there; a fact from a page he did not admit still waits there.
/// Not yet so: run once with the key declared `sync: vault` (and the install check let it through), the admission
/// row never reached the second machine, since the core's `setting.set_at_row` signs nothing at a pack's row (a
/// pack's row has no making for `core_setting::RowWrite` to name), and a row the fold writes there is stamped by the
/// machine, not by the Owner whose act the door asks for.
#[test]
#[ignore = "TRIAL[fo-c-gate-13c]: the admission is sync: install; a value at a pack's row is never signed, so it does not travel"]
fn an_admission_the_owner_set_on_one_machine_settles_an_import_on_another() {
    let mut first = vault();
    let mut second = first.pair_a_second_machine();
    let page = |vault: &mut Vault, text: &str| -> Id { vault.owner(verbs::ADD_PAGE, &PageArgs { text: text.into() }, elsewhere()) };
    let (admitted, other) = (page(&mut first, "a calendar"), page(&mut first, "another calendar"));
    let topic: Id = first.owner(verbs::PUT_TOPIC, &TopicArgs { name: "cellars".into(), text: "a text kept elsewhere".into(), page: admitted, made_up_view: false }, elsewhere());
    let set = first.owner_answer(SET_AT_ROW, &admit(admitted), elsewhere());
    first.done_or_confirmed(set, &SET_AT_ROW);
    let machine = second.this_machine();
    first.give(machine, None, &[verbs::IMPORT_FACT, powers::READ], Reach::Vault);
    // A Grant by name starts at "always ask"; the Owner's row lets reversible work go, as an import is.
    first.never_ask_for_reversible_work();
    first.give_a_full_copy(&mut second);
    let import = |vault: &mut Vault, value: &str, page: Id| -> Id { vault.owner(verbs::IMPORT_FACT, &FactArgs { topic, value: value.into(), page }, elsewhere()) };

    let there = import(&mut second, "a meeting at ten", admitted);
    assert_eq!(approval(&mut second, topic, there), ApprovalState::Approved, "admitted on the first machine: settled at birth on the second");
    let elsewhere_from = import(&mut second, "a meeting at eleven", other);
    assert_eq!(approval(&mut second, topic, elsewhere_from), ApprovalState::Proposed, "a page he did not admit still waits on the second");
}
