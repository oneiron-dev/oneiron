//! The sentences of the gate (the brief's section 6), one test each, named as the sentence.

use super::*;
use proofs_host::refused;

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
