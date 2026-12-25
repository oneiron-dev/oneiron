//! The rules a second reading asked for, one test each: the intent (its place, its bounds, its erase, also while a
//! fill is held), the proposer that lasts and the one lens names, a clear's undo, the whole file compared, the
//! actions compared, and a generator for each slot. And the design ruling on `lensadopt.select_own_proposal`: who
//! selects a version they proposed themselves, with the key on (the default) and off.

use super::*;
use pack_lens::forms::RenderSource;
use pack_lens_adoption::{keys, words};
use proofs_host::refused;

#[test]
fn a_generated_file_with_the_same_reads_and_layout_and_other_words_is_offered_and_the_same_file_is_unchanged() {
    let mut vault = vault();
    let line = line(&mut vault);
    let other = selector(&mut vault);
    let Regenerated::Offered { version: base, .. } = regen(&mut vault, line, "the base view") else { panic!("offered") };
    let base = offered(&mut vault, base);
    selected_by(&mut vault, &other, &base, None);
    assert_eq!(regen(&mut vault, line, "the base view"), Regenerated::Unchanged { version: base.version, generator: generator::PACK }, "the whole file again");
    let Regenerated::Offered { version: edit, layout_only: true, added: 0, removed: 0, .. } = regen(&mut vault, line, "a copy edit") else { panic!("other words in the same layout are a new version") };
    assert_ne!(edit, base.version);
}

// Guards against a version going live reading rows outside the caller's allowed read verbs.
#[test]
fn a_regeneration_naming_a_read_verb_the_caller_did_not_allow_is_rolled_back_with_nothing_kept() {
    let mut vault = vault();
    let line = line(&mut vault);
    assert_eq!(
        regen(&mut vault, line, "a verb it may not name"),
        Regenerated::RolledBack { phase: pack_lens_adoption::forms::RegenPhase::Validate, generator: generator::PACK },
        "a read verb outside the allowed set rolls the candidate back"
    );
    assert!(offers(&mut vault).offers.is_empty(), "nothing is offered");
    assert_eq!(live(&mut vault).version, None, "nothing goes live");
}

#[test]
fn with_the_default_keys_an_owner_selects_the_version_they_proposed_and_lens_draws_it() {
    let mut vault = vault();
    let this_pack = Value::Text(pack_lens_adoption::PACK.as_str().into());
    let named = vault.set(None, pack_lens::keys::LIVE_FILLER, this_pack);
    vault.done_or_confirmed(named, &Name::new("setting.set"));
    let own = proposed(&mut vault, "ledger_row");
    assert_eq!(
        render(&mut vault).source,
        RenderSource::Default,
        "a proposal alone is not live"
    );
    let _: SlotWritten = owner_at(&mut vault, verbs::SELECT, &select_args(&own, None));
    assert_eq!(live(&mut vault).version, Some(own.version));
    let drawn = render(&mut vault);
    assert_eq!(
        (drawn.source, drawn.version),
        (RenderSource::Live, Some(own.version))
    );
}

#[test]
fn with_the_default_keys_a_member_who_proposed_a_version_lacks_the_power_to_select_it() {
    let mut vault = vault();
    let member = vault.let_in("member", Some(home()));
    let propose = pack_lens::verbs::PROPOSE;
    let written = at(&file(lens_files::tree("ledger_row", false)));
    let answer = vault.call(Some(member.key), propose.clone(), written, home());
    let own: Proposed = decode(&done(answer, &propose).0);
    let select = at(&select_args(&own, None));
    let refusal = refused(vault.call(Some(member.key), verbs::SELECT, select, home()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{refusal}");
    assert_eq!(
        live(&mut vault).version,
        None,
        "the refused select changed nothing"
    );
}

#[test]
fn with_select_own_proposal_off_the_proposer_is_refused_and_another_holder_of_the_power_selects() {
    let mut vault = vault();
    let other = selector(&mut vault);
    set(&mut vault, keys::SELECT_OWN_PROPOSAL, Value::Bool(false));
    let version = proposed(&mut vault, "ledger_row");
    let select = at(&select_args(&version, None));
    let refusal = refused(vault.owner_frame(verbs::SELECT, select, home()));
    assert_eq!(refusal.word, words::OWN_PROPOSAL, "{refusal}");
    assert!(
        refusal.why.contains(keys::SELECT_OWN_PROPOSAL.as_str()),
        "names the key: {refusal}"
    );
    assert_eq!(
        live(&mut vault).version,
        None,
        "the refused select changed nothing"
    );
    selected_by(&mut vault, &other, &version, None);
    assert_eq!(
        live(&mut vault).version,
        Some(version.version),
        "someone else selects it"
    );
}

#[test]
fn a_cleared_slot_whose_version_stands_is_still_listed_by_lens_slots() {
    use pack_lens::forms::{ListedSlot, ListedSlots, SlotsArgs};
    use pack_lens_adoption::forms::ClearArgs;

    let mut vault = vault();
    let own = proposed(&mut vault, "ledger_row");
    let _: SlotWritten = owner_at(&mut vault, verbs::SELECT, &select_args(&own, None));
    assert_eq!(live(&mut vault).version, Some(own.version));

    let clear = ClearArgs { slot: slot(), replaces: Some(own.version) };
    let _: SlotWritten = owner_at(&mut vault, verbs::CLEAR, &clear);
    assert_eq!(live(&mut vault).version, None, "the slot is cleared");

    let seq_before = vault.host().gate().seq();
    let listed: ListedSlots = vault.owner(pack_lens::verbs::SLOTS, &SlotsArgs::default(), home());
    assert_eq!(
        listed.slots,
        [ListedSlot { pack: slot().pack, view: slot().view, version: own.version }],
        "a cleared slot whose version still stands is listed"
    );
    assert!(!listed.more);
    assert_eq!(vault.host().gate().seq(), seq_before, "lens.slots writes nothing");
    assert_eq!(live(&mut vault).version, None, "lens.slots selects nothing");
}
