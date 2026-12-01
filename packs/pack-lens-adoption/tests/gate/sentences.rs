//! The sentences of the gate (the brief's section 6), one test each, named as the sentence.

use super::*;
use pack_lens_adoption::forms::{ClearArgs, Comparison, Offers, RegenPhase, SelectArgs, SlotWritten};
use pack_lens_adoption::words;
use proofs_host::refused;

fn select(vault: &mut Vault, version: &Proposed, replaces: Option<Id>) -> SlotWritten {
    owner_at(vault, verbs::SELECT, &SelectArgs { slot: slot(), version: version.version, fingerprint: version.fingerprint, replaces })
}

fn offers(vault: &mut Vault) -> Offers {
    vault.owner(verbs::OFFERS, &SlotArgs { slot: slot() }, home())
}

/// How many versions `lens` keeps, counted in the stored rows after a close; the vault is opened again.
fn versions_in_lens(vault: &mut Vault) -> usize {
    let count = vault.stored_rows().iter().filter(|(key, _)| key.table.as_str() == "lens.version").count();
    vault.reopen();
    count
}

#[test]
fn after_select_render_draws_the_selected_version_after_clear_the_shipped_file_and_a_member_without_select_is_refused() {
    let mut vault = vault();
    let first = proposed(&mut vault, "list");
    assert_eq!(render(&mut vault), Drawn::Shipped, "no selection: lens draws the shipped file");
    select(&mut vault, &first, None);
    assert_eq!(render(&mut vault), Drawn::Live(first.version), "lens draws the selected version");
    // Close, reopen and tick: the same result once.
    vault.close();
    vault.reopen();
    vault.ticks(2);
    assert_eq!(render(&mut vault), Drawn::Live(first.version), "after a reopen and a tick the selection stands");
    // A member holds no `lensadopt.select` (the member's preset); the Gate refuses her before the body runs.
    let bea = vault.let_in("Bea", Some(home()));
    let second = proposed(&mut vault, "card");
    let args = SelectArgs { slot: slot(), version: second.version, fingerprint: second.fingerprint, replaces: Some(first.version) };
    let refusal = refused(vault.call(Some(bea.key), verbs::SELECT, at(&args), home()));
    assert!(!refusal.word.is_under(&pack_lens_adoption::PACK), "the Gate refused, not the body: {refusal}");
    assert_eq!(render(&mut vault), Drawn::Live(first.version), "the member's refused select changed nothing");
    let _: SlotWritten = owner_at(&mut vault, verbs::CLEAR, &ClearArgs { slot: slot(), replaces: Some(first.version) });
    assert_eq!(render(&mut vault), Drawn::Shipped, "after a clear lens draws the shipped file");
    let again = refused(vault.owner_frame(verbs::CLEAR, at(&ClearArgs { slot: slot(), replaces: None }), home()));
    assert_eq!(again.word, words::NOT_EXPECTED, "a slot with no live version is not cleared: {again}");
    assert_eq!(versions_in_lens(&mut vault), 2, "clearing leaves the versions in lens");
}

#[test]
fn a_regeneration_offers_layout_only_and_reads_changed_with_the_difference_and_an_unknown_atom_rolls_back_with_nothing_kept() {
    let mut vault = vault();
    set(&mut vault, keys::SELECT_OWN_PROPOSAL, Value::Bool(true));
    let line = line(&mut vault);
    let Regenerated::Offered { version: base, layout_only: false, added: 1, removed: 0 } = regen(&mut vault, line, "the base view") else { panic!("a first version is offered with its reads") };
    let base_fingerprint = offers(&mut vault).offers[0].fingerprint;
    select(&mut vault, &Proposed { version: base, fingerprint: base_fingerprint }, None);

    let Regenerated::Offered { version: layout, layout_only: true, .. } = regen(&mut vault, line, "another layout") else { panic!("another layout with the same reads is an offer, layout only") };
    assert_eq!(live(&mut vault).version, Some(base), "the old version stays live");

    let Regenerated::Offered { version: more, layout_only: false, added: 1, removed: 0 } = regen(&mut vault, line, "one more read") else { panic!("one more read verb: reads more") };
    let Regenerated::Offered { version: filter, layout_only: false, added: 1, removed: 1 } = regen(&mut vault, line, "another filter") else { panic!("the same verb with another filter: other rows") };
    let open = offers(&mut vault).offers;
    let of = |version: Id| open.iter().find(|offer| offer.version == version).map(|offer| offer.comparison.clone()).expect("an open offer");
    assert_eq!(of(layout), Comparison::LayoutOnly);
    assert_eq!(of(more), Comparison::ReadsChanged { added: vec![generator::tasks()], removed: Vec::new() });
    assert_eq!(of(filter), Comparison::ReadsChanged { added: vec![generator::notes("b")], removed: vec![generator::notes("a")] });

    let (versions, offered) = (versions_in_lens(&mut vault), open.len());
    assert_eq!(regen(&mut vault, line, "an unknown atom"), Regenerated::RolledBack { phase: RegenPhase::Validate });
    assert_eq!(versions_in_lens(&mut vault), versions, "no version kept");
    assert_eq!(offers(&mut vault).offers.len(), offered, "no offer");
    assert_eq!(live(&mut vault).version, Some(base), "the live version stays");
}

#[test]
fn a_regeneration_that_names_no_payers_line_is_refused() {
    let mut vault = vault();
    let _: pack_lens_adoption::forms::IntentSaved = owner_at(&mut vault, verbs::INTENT_SAVE, &IntentArgs { slot: slot(), text: "the base view".into() });
    let refusal = refused(vault.owner_frame(verbs::REGEN, paid(None, Some(100)), home()));
    assert_eq!(refusal.word.as_str(), "pack.input_frame", "{refusal}");
    assert!(vault.stored_rows().iter().all(|(key, _)| key.table != generator::CALLS), "the generator was not called");
}

#[test]
fn a_reader_with_no_grant_at_the_slots_place_gets_no_selection_and_no_offer() {
    let mut vault = vault();
    set(&mut vault, keys::SELECT_OWN_PROPOSAL, Value::Bool(true));
    let line = line(&mut vault);
    regen(&mut vault, line, "the base view");
    let first = proposed(&mut vault, "list");
    select(&mut vault, &first, None);
    assert_eq!(live(&mut vault).version, Some(first.version), "the Owner sees the selection");
    assert_eq!(offers(&mut vault).offers.len(), 1, "the Owner sees the offer");
    // A member of another place: no Grant at the slot's place.
    let cid = vault.let_in("Cid", Some(elsewhere()));
    for verb in [verbs::LIVE, verbs::OFFERS] {
        let refusal = refused(vault.call_as(&cid.key, verb.clone(), &SlotArgs { slot: slot() }, home()));
        assert!(!refusal.word.is_under(&pack_lens_adoption::PACK), "{verb}: the Gate refused: {refusal}");
    }
    // At his own place he reads the slot there, which holds nothing.
    let seen: Live = vault.done_by(Some(cid.key), verbs::LIVE, &SlotArgs { slot: slot() }, elsewhere());
    assert_eq!(seen.version, None, "no selection of another place");
    let seen: Offers = vault.done_by(Some(cid.key), verbs::OFFERS, &SlotArgs { slot: slot() }, elsewhere());
    assert!(seen.offers.is_empty(), "no offer of another place");
}

#[test]
fn with_the_defaults_the_proposer_is_refused_at_select_and_a_layout_only_version_is_not_live_until_switching_adopt_layout_only_on() {
    let mut vault = vault();
    let line = line(&mut vault);
    let first = proposed(&mut vault, "table");
    select(&mut vault, &first, None);
    let _: pack_lens_adoption::forms::IntentSaved = owner_at(&mut vault, verbs::INTENT_SAVE, &IntentArgs { slot: slot(), text: "another layout".into() });
    let Regenerated::Offered { version, layout_only: true, .. } = decode(&done(vault.owner_frame(verbs::REGEN, paid(Some(line), Some(100)), home()), &verbs::REGEN).0) else {
        panic!("a layout-only version is offered")
    };
    assert_eq!(live(&mut vault).version, Some(first.version), "a layout-only version is not live by default");
    let fingerprint = offers(&mut vault).offers[0].fingerprint;
    let args = SelectArgs { slot: slot(), version, fingerprint, replaces: Some(first.version) };
    let refusal = refused(vault.owner_frame(verbs::SELECT, at(&args), home()));
    assert_eq!(refusal.word, words::OWN_PROPOSAL, "{refusal}");
    assert!(refusal.why.contains(keys::SELECT_OWN_PROPOSAL.as_str()), "the refusal names the key that lets it through: {refusal}");
    // Switched on (a row in the list of changes: the Setting act's receipt changed a row of Setting's): the next
    // layout-only version goes live in the act that made it.
    let (_, receipt) = done(vault.set(None, keys::ADOPT_LAYOUT_ONLY, Value::Bool(true)), &Name::new("setting.set"));
    assert!(receipt.changed.iter().any(|key| key.table.as_str().starts_with("setting.")), "the switch left a row of Setting's: {:?}", receipt.changed);
    let _: pack_lens_adoption::forms::IntentSaved = owner_at(&mut vault, verbs::INTENT_SAVE, &IntentArgs { slot: slot(), text: "the base view".into() });
    let next: Regenerated = decode(&done(vault.owner_frame(verbs::REGEN, paid(Some(line), Some(100)), home()), &verbs::REGEN).0);
    let Regenerated::Adopted { version: adopted } = next else { panic!("the next layout-only version goes live: {next:?}") };
    assert_eq!(live(&mut vault).version, Some(adopted));
}

/// The cap of one line: a value of Line's key at the line's own item, set by the Owner at the vault's place.
fn cap(vault: &mut Vault, line: core_line::LineId, cap: i64) {
    use core_gate::core_body::part_a::setting::SlotValue;
    let slot = SlotValue { key: core_line::KEY_CAP, place: core_setting::SettingPlace::Item(line.0), value: Value::Int(cap) };
    let frame = ActInput { args: postcard::to_allocvec(&slot).expect("plain data"), ..ActInput::default() };
    done(vault.owner_frame(Name::new("setting.set"), frame, core_vault::log::log_place()), &Name::new("setting.set"));
}

fn generator_calls(vault: &mut Vault) -> u64 {
    let calls = vault.stored_rows().into_iter().filter(|(key, _)| key.table == generator::CALLS).find_map(|(_, row)| row.read::<u64>()).unwrap_or(0);
    vault.reopen();
    calls
}

fn spent(vault: &mut Vault, line: core_line::LineId) -> (u64, u64) {
    let seen: core_gate::core_body::part_b::line::LineSeen = vault.owner(Name::new("line.read"), &core_gate::core_body::part_b::line::LineArgs { line }, core_vault::log::log_place());
    (seen.held, seen.spent)
}

#[test]
fn on_a_line_whose_cap_is_under_the_quoted_maximum_a_regeneration_is_refused_and_the_generator_is_not_called() {
    let mut vault = vault();
    let line = line(&mut vault);
    cap(&mut vault, line, 50);
    let _: pack_lens_adoption::forms::IntentSaved = owner_at(&mut vault, verbs::INTENT_SAVE, &IntentArgs { slot: slot(), text: "the base view".into() });
    let refusal = refused(vault.owner_frame(verbs::REGEN, paid(Some(line), Some(100)), home()));
    assert_eq!(refusal.word.as_str(), "line.over_cap", "{refusal}");
    assert_eq!(generator_calls(&mut vault), 0, "the generator was not called");
    assert_eq!(spent(&mut vault, line), (0, 0), "nothing held, nothing spent");
    // Within the cap it runs, once.
    let _: Regenerated = decode(&done(vault.owner_frame(verbs::REGEN, paid(Some(line), Some(40)), home()), &verbs::REGEN).0);
    assert_eq!(generator_calls(&mut vault), 1);
    assert_eq!(spent(&mut vault, line), (0, 40));
}

#[test]
fn a_replay_of_a_regeneration_pays_once() {
    let mut vault = vault();
    let line = line(&mut vault);
    let _: pack_lens_adoption::forms::IntentSaved = owner_at(&mut vault, verbs::INTENT_SAVE, &IntentArgs { slot: slot(), text: "the base view".into() });
    let call = core_gate::types::CallId::of(&[b"lensadopt test", b"one regeneration"]);
    let input = paid(Some(line), Some(40)).encode();
    let first = vault.host().call_with_this_machines_key(call, verbs::REGEN, input.clone(), home()).expect("this machine signs");
    let again = vault.host().call_with_this_machines_key(call, verbs::REGEN, input, home()).expect("this machine signs");
    assert_eq!(done(first, &verbs::REGEN).0, done(again, &verbs::REGEN).0, "the replay answers as the first call did");
    assert_eq!(spent(&mut vault, line), (0, 40), "paid once");
    assert_eq!(generator_calls(&mut vault), 1, "the generator was called once");
    let open = offers(&mut vault).offers;
    assert_eq!(open.len(), 1, "one offer");
}

fn intent_saved(vault: &mut Vault, text: &str) -> Id {
    let saved: pack_lens_adoption::forms::IntentSaved = owner_at(vault, verbs::INTENT_SAVE, &IntentArgs { slot: slot(), text: text.into() });
    saved.intent
}

#[test]
fn an_erase_of_an_intent_leaves_no_word_of_it_in_any_stored_row() {
    let mut vault = vault();
    let words = b"zebra-quartz lantern intent";
    let entity = intent_saved(&mut vault, std::str::from_utf8(words).expect("text"));
    let holding = vault.tables_holding(words);
    assert!(!holding.is_empty(), "the words are stored before the erase");
    vault.reopen();
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, entity), home());
    let holding = vault.tables_holding(words);
    assert!(holding.is_empty(), "rows that still hold the intent's words: {holding:?}");
}

#[test]
fn two_selections_written_apart_on_two_machines_both_stand_on_the_first_and_the_newest_by_the_cores_stamp_is_live_there() {
    let mut vault = vault();
    let first = proposed(&mut vault, "list");
    // A second machine paired the real way; the Owner gives it the power to select with the core's verb (as mail's
    // tests give theirs the power to fetch).
    let mut other = vault.pair_a_second_machine();
    let machine = other.this_machine();
    vault.give(machine, None, &[verbs::SELECT, verbs::LIVE, lens_stand_in::EXPORT, lens_stand_in::CHECK, lens_stand_in::PROPOSE, core_pack_api::decls::grant::powers::READ], core_grant::Reach::At(home()));
    // The Owner's row that reversible work is not asked about (a machine with no role starts at "always ask").
    vault.never_ask_for_reversible_work();
    vault.exchange_with(&mut other);
    // Apart: each machine selects over the empty slot it sees; the second, a version it proposed itself.
    select(&mut vault, &first, None);
    let second = proposed(&mut other, "card");
    let args = SelectArgs { slot: slot(), version: second.version, fingerprint: second.fingerprint, replaces: None };
    done(other.owner_frame(verbs::SELECT, at(&args), home()), &verbs::SELECT);
    vault.exchange_with(&mut other);
    let rows = |vault: &mut Vault| {
        let count = vault.stored_rows().iter().filter(|(key, _)| key.table == pack_lens_adoption::kinds::SLOT).count();
        vault.reopen();
        count
    };
    assert_eq!(rows(&mut vault), 2, "both selections stay on the first machine");
    assert_eq!(live(&mut vault).version, Some(second.version), "the newest by the core's stamp is live");
    // NOT PROVED HERE (sentence 8 is NOT PASSED, LEAD.md): the second machine does not receive the first machine's
    // row of this plain table at the exchange (it holds 1 row of 2), so "the same rows give the same state" on both
    // machines cannot be shown yet.
    let _ = rows(&mut other);
}
