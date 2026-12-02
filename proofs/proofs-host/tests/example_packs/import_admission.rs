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

#[test]
fn an_imported_fact_lands_settled_only_from_a_page_the_owner_admitted_himself() {
    let mut vault = vault();
    let page = |vault: &mut Vault, text: &str| -> Id { vault.owner(verbs::ADD_PAGE, &PageArgs { text: text.into() }, elsewhere()) };
    let (admitted, other) = (page(&mut vault, "a calendar"), page(&mut vault, "another calendar"));
    let topic: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "cellars".into(), text: "a text kept elsewhere".into(), page: admitted, made_up_view: false }, elsewhere());
    let import = |vault: &mut Vault, value: &str, page: Id| -> Id { vault.owner(verbs::IMPORT_FACT, &FactArgs { topic, value: value.into(), page }, elsewhere()) };

    let before = import(&mut vault, "a meeting at nine", admitted);
    assert_eq!(approval(&mut vault, topic, before), ApprovalState::Proposed, "no admission: the import waits");
    done(vault.owner_answer(SET_AT_ROW, &admit(admitted), elsewhere()), &SET_AT_ROW);
    let after = import(&mut vault, "a meeting at ten", admitted);
    assert_eq!(approval(&mut vault, topic, after), ApprovalState::Approved, "the Owner admitted the page: settled at birth");
    let elsewhere_from = import(&mut vault, "a meeting at eleven", other);
    assert_eq!(approval(&mut vault, topic, elsewhere_from), ApprovalState::Proposed, "a page he did not admit still waits");

    let bea = vault.let_in("Bea", Some(home()));
    let refusal = refused(vault.call_as(&bea.key, SET_AT_ROW, &admit(other), elsewhere()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "{refusal}");
    let still = import(&mut vault, "a meeting at noon", other);
    assert_eq!(approval(&mut vault, topic, still), ApprovalState::Proposed, "a member set nothing: the import waits");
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

/// Need CAL-N1: the admission counts only when the Owner set it in his OWN act. A pack
/// whose body calls the core's `setting.set_at_row` inside the Owner's act, under a Grant of his that names the key,
/// is refused `gate.admission_not_own_act` and admits nothing; the Owner's direct set of the same value admits.
#[test]
fn an_owners_act_whose_bodys_nested_call_sets_the_admission_admits_nothing() {
    let (caller, caller_body) = calling(SET_AT_ROW);
    let mut vault = Vault::open(Build::default().with_pack(library::declaration(), library::body()).with_pack(caller.clone(), caller_body));
    vault.install(&library::declaration());
    vault.install(&caller);
    // The pack holds the power to set, the read that shows it the page and the Owner's Grant that names the risky
    // key: only the way the value is written stands between it and the admission.
    let names_the_key = setting_key_power(&KEY_IMPORT_SETTLES).expect("a key's power");
    vault.give(pack_holder(&calling_pack::PACK), None, &[SET, powers::READ, names_the_key], Reach::Vault);
    let page: Id = vault.owner(verbs::ADD_PAGE, &PageArgs { text: "a calendar".into() }, elsewhere());
    let topic: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "cellars".into(), text: "a text kept elsewhere".into(), page, made_up_view: false }, elsewhere());
    let import = |vault: &mut Vault, value: &str| -> Id { vault.owner(verbs::IMPORT_FACT, &FactArgs { topic, value: value.into(), page }, elsewhere()) };

    let called: Called = vault.owner(calling_pack::CALL, &admit(page), elsewhere());
    assert_eq!(called.refused.as_deref(), Some("gate.admission_not_own_act"), "the body's nested set inside the Owner's act: {called:?}");
    let through_a_body = import(&mut vault, "a meeting at nine");
    assert_eq!(approval(&mut vault, topic, through_a_body), ApprovalState::Proposed, "a body's set admits nothing");
    done(vault.owner_answer(SET_AT_ROW, &admit(page), elsewhere()), &SET_AT_ROW);
    let own = import(&mut vault, "a meeting at ten");
    assert_eq!(approval(&mut vault, topic, own), ApprovalState::Approved, "the Owner's direct set admits");
}

/// Need CAL-N1: a pack cannot give itself the admission. The library declares its import
/// key `true` by default and with no risky mark: a fact imported from a page waits, and so it does after the Owner
/// set that key `true` at the page, since the key is not declared as `import_settles_key` declares it.
#[test]
fn a_pack_that_declares_its_import_key_true_by_default_admits_nothing() {
    use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Sync};
    let mut declared = library::declaration();
    declared.keys.retain(|key| key.name != KEY_IMPORT_SETTLES);
    declared.keys.push(KeyDecl::new(KEY_IMPORT_SETTLES, Value::Bool(true), Value::Bool(false), CompareRule::NotComparable).at(&[PlaceKind::Row]).rows_of(&[kinds::PAGE]).sync(Sync::Install));
    let mut vault = Vault::open(Build::default().with_pack(declared.clone(), library::body_of(declared.clone())));
    vault.install(&declared);
    let page: Id = vault.owner(verbs::ADD_PAGE, &PageArgs { text: "a calendar".into() }, elsewhere());
    let topic: Id = vault.owner(verbs::PUT_TOPIC, &TopicArgs { name: "cellars".into(), text: "a text kept elsewhere".into(), page, made_up_view: false }, elsewhere());
    let import = |vault: &mut Vault, value: &str| -> Id { vault.owner(verbs::IMPORT_FACT, &FactArgs { topic, value: value.into(), page }, elsewhere()) };
    let by_default = import(&mut vault, "a meeting at nine");
    assert_eq!(approval(&mut vault, topic, by_default), ApprovalState::Proposed, "the pack's own default admits nothing");
    done(vault.owner_answer(SET_AT_ROW, &admit(page), elsewhere()), &SET_AT_ROW);
    let set = import(&mut vault, "a meeting at ten");
    assert_eq!(approval(&mut vault, topic, set), ApprovalState::Proposed, "a key in another shape admits nothing, whoever set it");
}
