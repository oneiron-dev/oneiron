//! The rules a second reading asked for, one test each: the intent (its place, its bounds, its erase), the proposer
//! that lasts, the whole file compared, and a generator for each slot.

use super::*;
use pack_lens_adoption::forms::SlotWritten;
use pack_lens_adoption::{kinds, words};
use proofs_host::refused;

fn other_slot() -> Slot {
    Slot { pack: Name::new("notes"), view: "archive".into() }
}

#[test]
fn an_erase_of_an_intent_after_a_regeneration_leaves_no_word_of_it_in_any_stored_row_with_the_pack_switched_off() {
    let mut vault = vault();
    let line = line(&mut vault);
    let words = b"zebra-quartz lantern intent";
    // The filler answers no tree for words it does not know: the request still carried them to it.
    let entity = intent(&mut vault, slot(), std::str::from_utf8(words).expect("text"), Some(generator::PACK));
    let _: Regenerated = decode(&done(vault.owner_frame(verbs::REGEN, paid(Some(line), Some(100)), home()), &verbs::REGEN).0);
    // And a regeneration that keeps a version, made while the intent's words stand beside it.
    regen(&mut vault, line, "the base view");
    let entity_again = intent(&mut vault, slot(), std::str::from_utf8(words).expect("text"), Some(generator::PACK));
    assert_eq!(entity, entity_again, "one intent for the slot at this place");
    assert_eq!(versions_in_lens(&mut vault), 1, "a version was proposed");
    assert!(!vault.tables_holding(words).is_empty(), "the words are stored before the erase");
    vault.reopen();
    let switch_off = Name::new("pack.switch_off");
    done(vault.owner_answer(switch_off.clone(), &pack_lens_adoption::PACK, core_vault::log::log_place()), &switch_off);
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, entity), home());
    let holding = vault.tables_holding(words);
    assert!(holding.is_empty(), "rows that still hold the intent's words: {holding:?}");
}

#[test]
fn the_same_view_at_two_places_keeps_two_intents() {
    let mut vault = vault();
    let here = intent(&mut vault, slot(), "words of the home place", None);
    let saved: IntentSaved =
        decode(&done(vault.owner_frame(verbs::INTENT_SAVE, at_place(&IntentArgs { slot: slot(), text: "words of the other place".into(), generator: None }, elsewhere()), elsewhere()), &verbs::INTENT_SAVE).0);
    assert_ne!(here, saved.intent, "two places, two entities");
    assert!(!vault.tables_holding(b"words of the home place").is_empty(), "the first place keeps its text");
    assert!(!vault.tables_holding(b"words of the other place").is_empty(), "the second place keeps its own");
}

#[test]
fn an_intent_that_is_empty_or_whitespace_or_over_the_bound_is_refused() {
    let mut vault = vault();
    let save = |vault: &mut Vault, text: &str| vault.owner_frame(verbs::INTENT_SAVE, at(&IntentArgs { slot: slot(), text: text.into(), generator: None }), home());
    for text in ["", " \n\t "] {
        assert_eq!(refused(save(&mut vault, text)).word, words::INTENT_EMPTY, "{text:?}");
    }
    set(&mut vault, keys::INTENT_TEXT_MAX, Value::Int(8));
    done(save(&mut vault, "12345678"), &verbs::INTENT_SAVE);
    let refusal = refused(save(&mut vault, "123456789"));
    assert_eq!(refusal.word, words::INTENT_TOO_LONG, "{refusal}");
    assert!(refusal.why.contains(keys::INTENT_TEXT_MAX.as_str()), "the refusal names the key: {refusal}");
}

#[test]
fn a_version_proposed_directly_or_selected_before_is_still_its_proposers_to_be_refused() {
    let mut vault = vault();
    let line = line(&mut vault);
    let other = selector(&mut vault);
    // Directly through `lens.propose`: lens publishes no proposer, so with the key off nobody selects it.
    let direct = proposed(&mut vault, &["slip"]);
    for who in [None, Some(other.key.clone())] {
        let refusal = refused(vault.call(who, verbs::SELECT, at(&select_args(&direct, None)), home()));
        assert_eq!(refusal.word, words::OWN_PROPOSAL, "{refusal}");
    }
    // Regenerated, selected by someone else, cleared: its proposer still may not select it.
    let Regenerated::Offered { version, .. } = regen(&mut vault, line, "the base view") else { panic!("offered") };
    let version = offered(&mut vault, version);
    done(vault.call(Some(other.key.clone()), verbs::SELECT, at(&select_args(&version, None)), home()), &verbs::SELECT);
    let _: SlotWritten = owner_at(&mut vault, verbs::CLEAR, &pack_lens_adoption::forms::ClearArgs { slot: slot(), replaces: Some(version.version) });
    let refusal = refused(vault.owner_frame(verbs::SELECT, at(&select_args(&version, None)), home()));
    assert_eq!(refusal.word, words::OWN_PROPOSAL, "selected once, its proposer is still its proposer: {refusal}");
    assert_eq!(stored(&mut vault, &kinds::PROPOSER), 1, "one row says who proposed it");
}

#[test]
fn a_generated_file_with_the_same_reads_and_layout_and_other_words_is_offered_and_the_same_file_is_unchanged() {
    let mut vault = vault();
    keys_on(&mut vault);
    let line = line(&mut vault);
    let Regenerated::Offered { version: base, .. } = regen(&mut vault, line, "the base view") else { panic!("offered") };
    let base = offered(&mut vault, base);
    let _: SlotWritten = owner_at(&mut vault, verbs::SELECT, &select_args(&base, None));
    assert_eq!(regen(&mut vault, line, "the base view"), Regenerated::Unchanged { version: base.version }, "the whole file again");
    let Regenerated::Offered { version: edit, layout_only: true, added: 0, removed: 0 } = regen(&mut vault, line, "a copy edit") else { panic!("other words in the same layout are a new version") };
    assert_ne!(edit, base.version);
}

#[test]
fn each_slot_regenerates_with_the_generator_its_own_row_names_and_a_slot_that_names_none_makes_no_version() {
    let mut vault = vault();
    let line = line(&mut vault);
    let (third, calls) = (Slot { pack: Name::new("notes"), view: "third".into() }, |vault: &mut Vault, pack: &Name| rows::<u64>(vault, &generator::calls(pack)));
    intent(&mut vault, slot(), "the base view", Some(generator::PACK));
    intent(&mut vault, other_slot(), "the base view", Some(generator::OTHER_PACK));
    intent(&mut vault, third.clone(), "the base view", None);
    done(vault.owner_frame(verbs::REGEN, paid_for(slot(), Some(line), Some(10)), home()), &verbs::REGEN);
    assert_eq!((calls(&mut vault, &generator::PACK), calls(&mut vault, &generator::OTHER_PACK)), (vec![1], Vec::new()), "the first slot's filler ran");
    done(vault.owner_frame(verbs::REGEN, paid_for(other_slot(), Some(line), Some(10)), home()), &verbs::REGEN);
    assert_eq!((calls(&mut vault, &generator::PACK), calls(&mut vault, &generator::OTHER_PACK)), (vec![1], vec![1]), "the second slot's filler ran");
    let refusal = refused(vault.owner_frame(verbs::REGEN, paid_for(third, Some(line), Some(10)), home()));
    assert_eq!(refusal.word, words::NO_GENERATOR, "{refusal}");
}
