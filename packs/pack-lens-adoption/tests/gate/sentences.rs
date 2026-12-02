//! The sentences of the gate (the brief's section 6), one test each, named as the sentence.

use pack_lens::forms::{RenderSource, RenderWhat};
use super::*;
use pack_lens_adoption::forms::{ClearArgs, Comparison, RegenPhase, SlotWritten};
use pack_lens_adoption::{kinds, words};
use proofs_host::refused;

/// What lens drew for the slot: from where, which version, and the tree.
fn drawn(vault: &mut Vault) -> (RenderSource, Option<Id>, String) {
    let rendered = render(vault);
    (rendered.source, rendered.version, rendered.render)
}

#[test]
fn after_select_render_draws_the_selected_version_after_clear_the_shipped_file_or_the_default_view_and_a_member_without_select_is_refused() {
    let mut vault = vault();
    let line = line(&mut vault);
    let other = selector(&mut vault);
    // The slot's pack ships no file: with no selection the real lens draws its default view.
    // (The default view lists what the vault holds, so its drawing changes as rows are written: its source is compared.)
    // The Owner names this pack as the filler of lens' port `lens.live` (lens' own Setting; empty: no filler).
    set(&mut vault, pack_lens::keys::LIVE_FILLER, Value::Text(pack_lens_adoption::PACK.as_str().into()));
    let shipped = drawn(&mut vault);
    assert_eq!((shipped.0, shipped.1), (RenderSource::Default, None), "no selection: lens' default view");
    // With the defaults: the Owner regenerates a version, and another person who holds the select selects it.
    let Regenerated::Offered { version: first, .. } = regen(&mut vault, line, "the base view") else { panic!("a first version is offered") };
    let first = offered(&mut vault, first);
    assert_eq!(drawn(&mut vault).0, RenderSource::Default, "an offer is not a selection: lens still draws its default view");
    selected_by(&mut vault, &other, &first, None);
    let selected = (RenderSource::Live, Some(first.version), render_of(&mut vault, RenderWhat::Version(first.version)).render);
    assert_ne!(selected.2, shipped.2, "the version's drawing is not the default view");
    assert_eq!(drawn(&mut vault), selected, "lens draws the selected version, through the port `lens.live` this pack fills");
    // Close, reopen and tick: the same source, version and tree.
    vault.close();
    vault.reopen();
    vault.ticks(2);
    assert_eq!(drawn(&mut vault), selected, "after a reopen and a tick the selection stands");
    // A member holds no `lensadopt.select` (the member's preset): the Gate refuses for the missing power.
    let member = vault.let_in("member", Some(home()));
    let second = proposed(&mut vault, "slip");
    let refusal = refused(vault.call(Some(member.key), verbs::SELECT, at(&select_args(&second, Some(first.version))), home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "the Gate refused for the power: {refusal}");
    assert_eq!(drawn(&mut vault), selected, "the member's refused select changed nothing");
    let _: SlotWritten = owner_at(&mut vault, verbs::CLEAR, &ClearArgs { slot: slot(), replaces: Some(first.version) });
    assert_eq!(drawn(&mut vault).0, RenderSource::Default, "after a clear lens draws its default view again");
    vault.close();
    vault.reopen();
    assert_eq!(drawn(&mut vault).0, RenderSource::Default, "and after a reopen too");
    let again = refused(vault.owner_frame(verbs::CLEAR, at(&ClearArgs { slot: slot(), replaces: None }), home()));
    assert_eq!(again.word, words::NOT_EXPECTED, "a slot with no live version is not cleared: {again}");
    assert_eq!(versions_in_lens(&mut vault), 2, "clearing leaves the versions in lens");
    // The real lens ships a file for its own slot (lens, about): after a clear it draws that file again, the shipped
    // source with the shipped tree.
    let about = Slot { pack: pack_lens::PACK, view: pack_lens::builtin::VIEW_ABOUT.into() };
    let lens_about = || RenderWhat::Slot(pack_lens::forms::Slot { pack: about.pack.clone(), view: about.view.clone() });
    let drawn_about = |vault: &mut Vault| {
        let rendered = render_of(vault, lens_about());
        (rendered.source, rendered.version, rendered.render)
    };
    let shipped_about = drawn_about(&mut vault);
    assert_eq!((shipped_about.0, shipped_about.1), (RenderSource::Shipped, None), "no selection: lens draws the file it ships for (lens, about)");
    let version: Proposed = owner_at(&mut vault, pack_lens::verbs::PROPOSE, &LensFile { slot: about.clone(), ..file(lens_files::tree("about", false)) });
    done(vault.call(Some(other.key.clone()), verbs::SELECT, at(&SelectArgs { slot: about.clone(), version: version.version, fingerprint: version.fingerprint, replaces: None }), home()), &verbs::SELECT);
    assert_eq!(drawn_about(&mut vault).0, RenderSource::Live, "the selected version is drawn");
    let _: SlotWritten = owner_at(&mut vault, verbs::CLEAR, &ClearArgs { slot: about.clone(), replaces: Some(version.version) });
    assert_eq!(drawn_about(&mut vault), shipped_about, "after a clear lens draws the shipped file again: its source and its tree");
}

#[test]
fn a_regeneration_offers_layout_only_and_reads_changed_with_the_difference_and_an_unknown_atom_rolls_back_with_nothing_kept() {
    let mut vault = vault();
    let line = line(&mut vault);
    let other = selector(&mut vault);
    let Regenerated::Offered { version: base, layout_only: false, added: 1, removed: 0, .. } = regen(&mut vault, line, "the base view") else { panic!("a first version is offered with its reads") };
    let base = offered(&mut vault, base);
    selected_by(&mut vault, &other, &base, None);

    let Regenerated::Offered { version: layout, layout_only: true, .. } = regen(&mut vault, line, "another layout") else { panic!("another layout with the same reads is an offer, layout only") };
    assert_eq!(live(&mut vault).version, Some(base.version), "the old version stays live");

    let Regenerated::Offered { version: more, layout_only: false, added: 1, removed: 0, .. } = regen(&mut vault, line, "one more read") else { panic!("one more read verb: reads more") };
    let Regenerated::Offered { version: filter, layout_only: false, added: 1, removed: 1, .. } = regen(&mut vault, line, "another filter") else { panic!("the same verb with another filter: other rows") };
    let open = offers(&mut vault).offers;
    let of = |version: Id| open.iter().find(|offer| offer.version == version).map(|offer| (offer.layout_only, offer.against, offer.comparison.clone())).expect("an open offer");
    assert_eq!(of(layout), (true, Some(base.version), Some(Comparison::LayoutOnly)), "the stored label and the comparison made again agree");
    assert_eq!(of(more), (false, Some(base.version), Some(Comparison::ReadsChanged { added: vec![generator::tasks()], removed: Vec::new() })));
    assert_eq!(of(filter), (false, Some(base.version), Some(Comparison::ReadsChanged { added: vec![generator::notes("b")], removed: vec![generator::notes("a")] })));

    // A roll back keeps nothing: the same versions in lens, the same rows of this pack, the same open offers.
    let ids = |vault: &mut Vault| offers(vault).offers.iter().map(|offer| offer.version).collect::<Vec<_>>();
    let before = (versions_in_lens(&mut vault), stored(&mut vault, &kinds::SLOT), stored(&mut vault, &kinds::PROPOSER), ids(&mut vault));
    assert_eq!((before.0, before.2, before.3.len()), (4, 4, 3), "four versions kept, each with its proposer; three still open");
    let mut tries = 0;
    // A candidate of another pair than the INSTALLED lens's (a newer apps contract, an older kit) is rolled back
    // (turned round in the third mend run: the case held a candidate to the live version's pair).
    for (intent, phase) in [("an unknown atom", RegenPhase::Validate), ("a verb it may not name", RegenPhase::Validate), ("another apps contract", RegenPhase::Validate), ("an older kit", RegenPhase::Validate), ("no tree", RegenPhase::Compile)] {
        assert_eq!(regen(&mut vault, line, intent), Regenerated::RolledBack { phase, generator: generator::PACK }, "{intent}");
        assert_eq!((versions_in_lens(&mut vault), stored(&mut vault, &kinds::PROPOSER), ids(&mut vault)), (before.0, before.2, before.3.clone()), "{intent}: no version, no proposer, no offer");
        // The generator named again and the intent saved again into the same entity write no row of the slot.
        tries += 1;
        assert_eq!(stored(&mut vault, &kinds::SLOT), before.1, "{intent} (try {tries}): no offer row, no row for a value that holds");
    }
    assert_eq!(live(&mut vault).version, Some(base.version), "the live version stays");
}

#[test]
fn a_regeneration_that_names_no_payers_line_is_refused() {
    let mut vault = vault();
    generator_set(&mut vault, slot(), Some(generator::PACK));
    intent(&mut vault, slot(), "the base view");
    let refusal = refused(vault.owner_frame(verbs::REGEN, paid(None, Some(100)), home()));
    assert_eq!(refusal.word.as_str(), "pack.input_frame", "{refusal}");
    assert_eq!(stored(&mut vault, &generator::calls(&generator::PACK)), 0, "the generator was not called");
}

#[test]
fn a_reader_with_no_grant_at_the_slots_place_gets_no_selection_and_no_offer() {
    let mut vault = vault();
    let line = line(&mut vault);
    let other = selector(&mut vault);
    regen(&mut vault, line, "the base view");
    let first = proposed(&mut vault, "ledger_row");
    selected_by(&mut vault, &other, &first, None);
    assert_eq!(live(&mut vault).version, Some(first.version), "the Owner sees the selection");
    assert_eq!(offers(&mut vault).offers.len(), 1, "the Owner sees the offer");
    // A member of another place: no Grant at the slot's place.
    let reader = vault.let_in("other-place-reader", Some(elsewhere()));
    for verb in [verbs::LIVE, verbs::OFFERS] {
        let refusal = refused(vault.call_as(&reader.key, verb.clone(), &SlotArgs { slot: slot() }, home()));
        assert!(refusal.word.as_str().starts_with("grant."), "{verb}: the Gate refused for the Grant: {refusal}");
    }
    // A person let in with no Grant at all, at the slot's own place: the Gate refuses both reads.
    let no_grant = vault.let_in("no-grant-reader", None);
    for verb in [verbs::LIVE, verbs::OFFERS] {
        let refusal = refused(vault.call_as(&no_grant.key, verb.clone(), &SlotArgs { slot: slot() }, home()));
        assert!(refusal.word.as_str().starts_with("grant."), "{verb}: refused for the missing Grant: {refusal}");
    }
    // At their own place they read the slot there, which holds nothing.
    let seen: Live = vault.done_by(Some(reader.key), verbs::LIVE, &SlotArgs { slot: slot() }, elsewhere());
    assert_eq!(seen.version, None, "no selection of another place");
    let seen: Offers = vault.done_by(Some(reader.key), verbs::OFFERS, &SlotArgs { slot: slot() }, elsewhere());
    assert!(seen.offers.is_empty(), "no offer of another place");
}

#[test]
fn with_the_defaults_the_proposer_is_refused_at_select_and_a_layout_only_version_is_not_live_until_someone_else_selects_it_or_adopt_layout_only_is_on() {
    let mut vault = vault();
    let line = line(&mut vault);
    let other = selector(&mut vault);
    // The defaults: the proposer of a version is refused, and the refusal names the key; another person selects it.
    let Regenerated::Offered { version: base, .. } = regen(&mut vault, line, "the base view") else { panic!("a first version is offered") };
    let base = offered(&mut vault, base);
    let refusal = refused(vault.owner_frame(verbs::SELECT, at(&select_args(&base, None)), home()));
    assert_eq!(refusal.word, words::OWN_PROPOSAL, "{refusal}");
    assert!(refusal.why.contains(keys::SELECT_OWN_PROPOSAL.as_str()), "the refusal names the key that lets it through: {refusal}");
    done(vault.call(Some(other.key), verbs::SELECT, at(&select_args(&base, None)), home()), &verbs::SELECT);
    assert_eq!(live(&mut vault).version, Some(base.version), "someone else selected the default offer");

    // A layout-only version is not live, and its proposer is still refused: the refusal names both keys.
    let Regenerated::Offered { version: layout, layout_only: true, .. } = regen(&mut vault, line, "another layout") else { panic!("a layout-only version is offered") };
    let layout = offered(&mut vault, layout);
    assert_eq!(live(&mut vault).version, Some(base.version), "a layout-only version is not live by default");
    let refusal = refused(vault.owner_frame(verbs::SELECT, at(&select_args(&layout, Some(base.version))), home()));
    assert_eq!(refusal.word, words::OWN_PROPOSAL, "{refusal}");
    assert!(refusal.why.contains(keys::ADOPT_LAYOUT_ONLY.as_str()), "a layout-only version: the refusal names the adopt key too: {refusal}");

    // Switched on: the list of changes holds a row that names THIS key, from its default (off) to on.
    let (_, receipt) = done(vault.set(None, keys::ADOPT_LAYOUT_ONLY, Value::Bool(true)), &Name::new("setting.set"));
    let stored_rows = vault.stored_rows();
    vault.reopen();
    let changes: Vec<core_setting::ChangeRow> =
        stored_rows.iter().filter(|(key, _)| key.table == core_setting::TABLE_CHANGE && receipt.changed.contains(key)).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    let switched = changes.iter().filter(|change| change.key == keys::ADOPT_LAYOUT_ONLY).collect::<Vec<_>>();
    let [core_setting::ChangeRow { of: core_setting::ChangeOf::Value { from, to, .. }, .. }] = switched.as_slice() else { panic!("one change of this key: {changes:?}") };
    assert_eq!((from.clone().unwrap_or(Value::Bool(false)), to.clone()), (Value::Bool(false), Some(Value::Bool(true))), "from off to on");
    // The key gives no power: a member with no `lensadopt.select` is still refused by the Gate.
    let member = vault.let_in("member", Some(home()));
    let refusal = refused(vault.call(Some(member.key), verbs::SELECT, at(&select_args(&layout, Some(base.version))), home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "{refusal}");
    // The proposer's own layout-only version goes live at their NEXT call (two calls: not one act).
    done(vault.owner_frame(verbs::SELECT, at(&select_args(&layout, Some(base.version))), home()), &verbs::SELECT);
    assert_eq!(live(&mut vault).version, Some(layout.version), "the layout-only version is live");
    // A version that reads more stays the proposer's to be refused, key on or not.
    let Regenerated::Offered { version: more, layout_only: false, .. } = regen(&mut vault, line, "one more read") else { panic!("reads more") };
    let more = offered(&mut vault, more);
    let refusal = refused(vault.owner_frame(verbs::SELECT, at(&select_args(&more, Some(layout.version))), home()));
    assert_eq!(refusal.word, words::OWN_PROPOSAL, "{refusal}");

    // IN ONE ACT, with the key on: `lensadopt.regenerate_and_adopt` (a power of its own, the Owner's and the
    // admin's) makes the next layout-only version and it is live when the act is done.
    let adopted = regen_with(&mut vault, verbs::REGEN_AND_ADOPT, line, "the base view");
    let Regenerated::Adopted { version: adopted, .. } = adopted else { panic!("the next layout-only version goes live in the one act: {adopted:?}") };
    let now = live(&mut vault);
    assert_eq!((now.version, now.selected_by), (Some(adopted), Some(vault.owner_person().0)), "live, selected by the caller the Gate judged");
    assert!(offers(&mut vault).offers.iter().all(|offer| offer.version != adopted), "and it is no open offer");
    // Any other outcome of that verb is offered and nothing is selected.
    let Regenerated::Offered { layout_only: false, .. } = regen_with(&mut vault, verbs::REGEN_AND_ADOPT, line, "one more read") else { panic!("reads more: offered") };
    assert_eq!(live(&mut vault).version, Some(adopted), "a version that reads more is not selected by it");
    // A member holds `lensadopt.regen` and not this power: the Gate refuses, and nothing is paid.
    let before = (spent(&mut vault, line), generator_calls(&mut vault, &generator::PACK));
    let refusal = refused(vault.call(Some(member.key), verbs::REGEN_AND_ADOPT, paid(Some(line), Some(100)), home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "{refusal}");
    assert_eq!((spent(&mut vault, line), generator_calls(&mut vault, &generator::PACK)), before, "nothing held or spent, the generator not called");
    // With the key off again the same verb offers a layout-only version and selects nothing.
    set(&mut vault, keys::ADOPT_LAYOUT_ONLY, Value::Bool(false));
    let Regenerated::Offered { layout_only: true, .. } = regen_with(&mut vault, verbs::REGEN_AND_ADOPT, line, "another layout") else { panic!("layout only: offered") };
    assert_eq!(live(&mut vault).version, Some(adopted), "with the key off nothing is selected");
}

pub(super) fn spent(vault: &mut Vault, line: core_line::LineId) -> (u64, u64) {
    let seen: core_gate::core_body::part_b::line::LineSeen = vault.owner(Name::new("line.read"), &core_gate::core_body::part_b::line::LineArgs { line }, core_vault::log::log_place());
    (seen.held, seen.spent)
}

pub(super) fn generator_calls(vault: &mut Vault, pack: &Name) -> u64 {
    rows::<u64>(vault, &generator::calls(pack)).first().copied().unwrap_or(0)
}

#[test]
fn on_a_line_whose_cap_is_under_the_quoted_maximum_a_regeneration_is_refused_and_the_generator_is_not_called() {
    let mut vault = vault();
    let payer = vault.owner_person();
    let unit = proofs_host::Unit::new(proofs_host::UnitClass::Credit, pack_lens_adoption::UNIT_MODEL_CREDIT);
    let line = vault.open_line_with_cap(payer, unit, home(), 50);
    generator_set(&mut vault, slot(), Some(generator::PACK));
    intent(&mut vault, slot(), "the base view");
    let refusal = refused(vault.owner_frame(verbs::REGEN, paid(Some(line), Some(100)), home()));
    assert_eq!(refusal.word.as_str(), "line.over_cap", "{refusal}");
    assert_eq!(generator_calls(&mut vault, &generator::PACK), 0, "the generator was not called");
    assert_eq!(spent(&mut vault, line), (0, 0), "nothing held, nothing spent");
    // Within the cap it runs, once.
    let _: Regenerated = decode(&done(vault.owner_frame(verbs::REGEN, paid(Some(line), Some(40)), home()), &verbs::REGEN).0);
    assert_eq!(generator_calls(&mut vault, &generator::PACK), 1);
    assert_eq!(spent(&mut vault, line), (0, 40));
}

#[test]
fn a_replay_of_a_regeneration_pays_once() {
    let mut vault = vault();
    let line = line(&mut vault);
    generator_set(&mut vault, slot(), Some(generator::PACK));
    intent(&mut vault, slot(), "the base view");
    let call = core_gate::types::CallId::of(&[b"lensadopt test", b"one regeneration"]);
    let input = paid(Some(line), Some(40)).encode();
    let first = vault.host().call_with_this_machines_key(call, verbs::REGEN, input.clone(), home()).expect("this machine signs");
    let again = vault.host().call_with_this_machines_key(call, verbs::REGEN, input, home()).expect("this machine signs");
    assert_eq!(done(first, &verbs::REGEN).0, done(again, &verbs::REGEN).0, "the replay answers as the first call did");
    assert_eq!(spent(&mut vault, line), (0, 40), "paid once");
    assert_eq!(generator_calls(&mut vault, &generator::PACK), 1, "the generator was called once");
    assert_eq!(offers(&mut vault).offers.len(), 1, "one offer");
}

#[test]
fn two_selections_written_apart_on_two_machines_both_stand_on_both_and_the_newest_by_the_cores_stamp_is_live_on_both() {
    let mut vault = vault();
    let person = selector(&mut vault);
    // Two versions the Owner proposed: with the defaults another actor selects each (a person here, the machine there).
    let (first, second) = (proposed(&mut vault, "ledger_row"), proposed(&mut vault, "slip"));
    // A second machine paired the real way; the Owner gives it the power to select with the core's verb, the row
    // that reversible work is not asked about (a machine with no role starts at "always ask"), and a full copy.
    let mut other = vault.pair_a_second_machine();
    let machine = other.this_machine();
    vault.give(machine, None, &[verbs::SELECT, verbs::LIVE, pack_lens::verbs::EXPORT, pack_lens::verbs::CHECK, core_pack_api::decls::grant::powers::READ], core_grant::Reach::Vault);
    vault.never_ask_for_reversible_work();
    vault.give_a_full_copy(&mut other);
    // Apart: each machine selects over the empty slot it sees.
    selected_by(&mut vault, &person, &first, None);
    done(other.owner_frame(verbs::SELECT, at(&select_args(&second, None)), home()), &verbs::SELECT);
    vault.exchange_with(&mut other);
    // Both rows, with both stamps, on both machines; and the same live version, the newest by the core's stamp.
    let slot_rows = |vault: &mut Vault| {
        let mut rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::SLOT).map(|(key, row)| (key, row.stamp)).collect();
        vault.reopen();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows
    };
    let (here, there) = (slot_rows(&mut vault), slot_rows(&mut other));
    assert_eq!(here.len(), 2, "both selections stand on the first machine");
    assert_eq!(here, there, "the second machine holds the same two rows with the same stamps");
    let newest = here.iter().max_by_key(|(_, stamp)| (stamp.when, stamp.basis)).map(|(_, stamp)| stamp.who).expect("two rows");
    let seen: Live = decode(&done(other.as_this_machine(verbs::LIVE, &SlotArgs { slot: slot() }, home()), &verbs::LIVE).0);
    let here = live(&mut vault);
    assert_eq!((here.version, here.selected_by), (seen.version, seen.selected_by), "the same rows give the same live version on both machines");
    assert_eq!(here.selected_by, Some(newest), "and it is the selection with the newest stamp of the core's");
    assert!([Some(first.version), Some(second.version)].contains(&here.version));
}
