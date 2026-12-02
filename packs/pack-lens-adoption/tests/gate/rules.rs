//! The rules a second reading asked for, one test each: the intent (its place, its bounds, its erase, also while a
//! fill is held), the proposer that lasts and the one lens names, a clear's undo, the whole file compared, the
//! actions compared, and a generator for each slot.

use super::sentences::{generator_calls, spent};
use super::*;
use core_gate::types::CallAnswer;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_lens_adoption::forms::{ClearArgs, Comparison};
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
    // A regeneration FIRST, while the intent's words stand: the generator is handed them and a version is kept.
    generator_set(&mut vault, slot(), Some(generator::PACK));
    let entity = intent(&mut vault, slot(), std::str::from_utf8(words).expect("text"));
    let Regenerated::Offered { .. } = decode(&done(vault.owner_frame(verbs::REGEN, paid(Some(line), Some(100)), home()), &verbs::REGEN).0) else { panic!("a version is offered") };
    assert_eq!(versions_in_lens(&mut vault), 1, "a version was proposed from the intent");
    assert!(!vault.tables_holding(words).is_empty(), "the words are stored before the erase");
    vault.reopen();
    // The rows of this pack that name the intent by its id (stored or as hex text).
    let naming = |vault: &mut Vault| {
        let mut tables = vault.tables_holding(&entity.to_stored());
        vault.reopen();
        tables.extend(vault.tables_holding(entity.to_hex().as_bytes()));
        vault.reopen();
        tables.retain(|table| table.starts_with("lensadopt."));
        tables
    };
    let link = format!("{0} ({0})", kinds::INTENT_LINK);
    assert_eq!(naming(&mut vault), vec![link], "before the erase one row of the pack names the intent: the slot's link");
    let switch_off = Name::new("pack.switch_off");
    done(vault.owner_answer(switch_off.clone(), &pack_lens_adoption::PACK, core_vault::log::log_place()), &switch_off);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, entity), home());
    assert_eq!(naming(&mut vault), Vec::<String>::new(), "after the erase no row of the pack names the intent");
    let holding = vault.tables_holding(words);
    assert!(holding.is_empty(), "rows that still hold the intent's words: {holding:?}");
}

/// ADOPT-TWO-WAYS (the lead's ruling): with `lensadopt.adopt_layout_only` on, the proposer's own select is taken only
/// when the version is layout-only against the version live AT THAT SELECT, compared again: no flag stored at the
/// proposal is trusted. (With the key off both ways are refused for the proposer: the gate's sentence 4.)
#[test]
fn with_adopt_layout_only_on_the_proposers_select_is_judged_against_the_version_live_at_that_select() {
    let mut vault = vault();
    let line = line(&mut vault);
    let other = selector(&mut vault);
    set(&mut vault, keys::ADOPT_LAYOUT_ONLY, Value::Bool(true));
    let Regenerated::Offered { version: base, .. } = regen(&mut vault, line, "the base view") else { panic!("a first version is offered") };
    let base = offered(&mut vault, base);
    selected_by(&mut vault, &other, &base, None);
    let Regenerated::Offered { version: layout, layout_only: true, .. } = regen(&mut vault, line, "another layout") else { panic!("layout-only against the base") };
    let layout = offered(&mut vault, layout);
    let Regenerated::Offered { version: more, layout_only: false, .. } = regen(&mut vault, line, "one more read") else { panic!("reads more") };
    let more = offered(&mut vault, more);
    selected_by(&mut vault, &other, &more, Some(base.version));
    // Layout-only when it was proposed, and not against the version live now: refused at the proposer's select.
    let refusal = refused(vault.owner_frame(verbs::SELECT, at(&select_args(&layout, Some(more.version))), home()));
    assert_eq!(refusal.word, words::OWN_PROPOSAL, "{refusal}");
    assert_eq!(live(&mut vault).version, Some(more.version), "the refused select changed nothing");
    // The Owner's own version with the live version's reads and another layout, proposed with no offer and so no
    // stored flag: layout-only against the version live now, it is taken at the Owner's select.
    let same_reads = LensFile { reads: vec![generator::notes("a"), generator::tasks()], ..file(lens_files::tree("a", true)) };
    let own: Proposed = owner_at(&mut vault, pack_lens::verbs::PROPOSE, &same_reads);
    done(vault.owner_frame(verbs::SELECT, at(&select_args(&own, Some(more.version))), home()), &verbs::SELECT);
    assert_eq!(live(&mut vault).version, Some(own.version), "layout-only against the live version: the proposer's select is taken");
}

const HELD_WORDS: &[u8] = b"zebra-quartz lantern intent";

/// A member saves an intent of [`HELD_WORDS`] and regenerates with a filler whose entry is held for the Owner: the
/// regeneration waits, and the Gate's held row keeps the fill's request, the intent's words.
fn a_members_held_regeneration(vault: &mut Vault) -> (LetIn, LineId, Id) {
    let member = vault.let_in("member", Some(home()));
    let unit = proofs_host::Unit::new(proofs_host::UnitClass::Credit, pack_lens_adoption::UNIT_MODEL_CREDIT);
    let line = vault.open_line_with_cap(member.person, unit, home(), 1_000);
    generator_set(vault, slot(), Some(generator::SENDING_PACK));
    let text = std::str::from_utf8(HELD_WORDS).expect("text").to_string();
    let saved: IntentSaved = decode(&done(vault.call(Some(member.key), verbs::INTENT_SAVE, at(&IntentArgs { slot: slot(), text }), home()), &verbs::INTENT_SAVE).0);
    let held = vault.call(Some(member.key), verbs::REGEN, paid(Some(line), Some(100)), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the member's regeneration is held with its filler: {held:?}");
    let kept = vault.tables_holding(HELD_WORDS);
    vault.reopen();
    assert!(kept.iter().any(|table| table.starts_with("gate.held")), "the held fill keeps its request, the intent's words: {kept:?}");
    (member, line, saved.intent)
}

/// The generator's request holds the intent's words and is bound to the intent's row: a member's regeneration
/// whose filler is held for the Owner, then the erase of the intent. No stored row keeps the words, the Owner's yes
/// afterwards calls no generator and pays nothing, and no version is made.
#[test]
fn an_erase_of_the_intent_while_a_members_regeneration_is_held_takes_the_words_and_the_owners_yes_then_pays_nothing() {
    let mut vault = vault();
    let (_, line, intent) = a_members_held_regeneration(&mut vault);
    vault.erase_confirmed(&RowKey::by_id(TABLE_ENTITY, intent), home());
    vault.ticks_and_refusals(8);
    let kept = vault.tables_holding(HELD_WORDS);
    vault.reopen();
    assert_eq!(kept, Vec::<String>::new(), "no stored row keeps the erased intent's words");
    vault.confirm_every_open_ask();
    assert_eq!(generator_calls(&mut vault, &generator::SENDING_PACK), 0, "the Owner's yes after the erase calls no generator");
    assert_eq!(spent(&mut vault, line), (0, 0), "nothing is held and nothing is paid");
    assert_eq!((versions_in_lens(&mut vault), offers(&mut vault).offers.len()), (0, 0), "no version, no offer");
}

/// The twin, a CHANGE of the intent while the fill is held: the member saves other words, then the Owner says yes.
/// The held fill is not resumed with the words it was asked with: no generator is called and nothing is paid.
#[test]
fn a_change_of_the_intent_while_a_members_regeneration_is_held_ends_the_fill_and_the_owners_yes_calls_no_generator() {
    let mut vault = vault();
    let (member, line, _) = a_members_held_regeneration(&mut vault);
    done(vault.call(Some(member.key), verbs::INTENT_SAVE, at(&IntentArgs { slot: slot(), text: "another layout".into() }), home()), &verbs::INTENT_SAVE);
    vault.confirm_every_open_ask();
    let kept = vault.tables_holding(HELD_WORDS);
    vault.reopen();
    assert!(!kept.iter().any(|table| table.starts_with("gate.")), "the Gate keeps the first words no longer: {kept:?}");
    assert_eq!(generator_calls(&mut vault, &generator::SENDING_PACK), 0, "the fill asked with the first words is not sent");
    assert_eq!(spent(&mut vault, line), (0, 0), "nothing is held and nothing is paid");
}

#[test]
fn the_same_view_at_two_places_keeps_two_intents() {
    let mut vault = vault();
    let here = intent(&mut vault, slot(), "words of the home place");
    let saved: IntentSaved =
        decode(&done(vault.owner_frame(verbs::INTENT_SAVE, at_place(&IntentArgs { slot: slot(), text: "words of the other place".into() }, elsewhere()), elsewhere()), &verbs::INTENT_SAVE).0);
    assert_ne!(here, saved.intent, "two places, two entities");
    assert!(!vault.tables_holding(b"words of the home place").is_empty(), "the first place keeps its text");
    assert!(!vault.tables_holding(b"words of the other place").is_empty(), "the second place keeps its own");
}

#[test]
fn an_intent_that_is_empty_or_whitespace_or_over_the_bound_is_refused() {
    let mut vault = vault();
    let save = |vault: &mut Vault, text: &str| vault.owner_frame(verbs::INTENT_SAVE, at(&IntentArgs { slot: slot(), text: text.into() }), home());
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
fn a_version_proposed_directly_is_refused_only_for_its_proposer_and_one_selected_before_is_still_its_proposers() {
    let mut vault = vault();
    let line = line(&mut vault);
    let other = selector(&mut vault);
    // Directly through the real `lens.propose`: `Exported.proposer` names the Owner, no row of this pack does, and
    // with the default keys only the proposer is refused. (A version lens names no proposer of is refused for
    // everyone in src; the real lens always names one, so no vault reaches that case.)
    let direct = proposed(&mut vault, "slip");
    assert_eq!(stored(&mut vault, &kinds::PROPOSER), 0, "no row of this pack names the direct version's proposer");
    let refusal = refused(vault.owner_frame(verbs::SELECT, at(&select_args(&direct, None)), home()));
    assert_eq!(refusal.word, words::OWN_PROPOSAL, "{refusal}");
    selected_by(&mut vault, &other, &direct, None);
    // Regenerated, selected by someone else and cleared by THEM: its proposer still may not select it.
    let Regenerated::Offered { version, .. } = regen(&mut vault, line, "the base view") else { panic!("offered") };
    let version = offered(&mut vault, version);
    selected_by(&mut vault, &other, &version, Some(direct.version));
    done(vault.call(Some(other.key), verbs::CLEAR, at(&ClearArgs { slot: slot(), replaces: Some(version.version) }), home()), &verbs::CLEAR);
    let refusal = refused(vault.owner_frame(verbs::SELECT, at(&select_args(&version, None)), home()));
    assert_eq!(refusal.word, words::OWN_PROPOSAL, "selected once and cleared by another, its proposer is still its proposer: {refusal}");
    assert_eq!(stored(&mut vault, &kinds::PROPOSER), 1, "one row says who proposed it");
}

/// The undo `lensadopt.clear` names: the one who cleared puts back exactly the version their clear took away,
/// whoever proposed it; another version of their own is judged as every selection is.
#[test]
fn the_one_who_cleared_puts_back_the_version_the_clear_took_away_and_is_refused_another_version_of_their_own() {
    let mut vault = vault();
    let line = line(&mut vault);
    let other = selector(&mut vault);
    let Regenerated::Offered { version: first, .. } = regen(&mut vault, line, "the base view") else { panic!("offered") };
    let first = offered(&mut vault, first);
    selected_by(&mut vault, &other, &first, None);
    let Regenerated::Offered { version: second, .. } = regen(&mut vault, line, "one more read") else { panic!("offered") };
    let second = offered(&mut vault, second);
    let clear = |vault: &mut Vault| -> SlotWritten { owner_at(vault, verbs::CLEAR, &ClearArgs { slot: slot(), replaces: Some(first.version) }) };
    // The proposer clears and puts back.
    clear(&mut vault);
    let _: SlotWritten = owner_at(&mut vault, verbs::SELECT, &select_args(&first, None));
    assert_eq!(live(&mut vault).version, Some(first.version), "the clear is undone by the one who cleared");
    // The proposer clears and tries another of their own versions.
    clear(&mut vault);
    let refusal = refused(vault.owner_frame(verbs::SELECT, at(&select_args(&second, None)), home()));
    assert_eq!(refusal.word, words::OWN_PROPOSAL, "another version of their own is not a way back: {refusal}");
    assert_eq!(live(&mut vault).version, None);
}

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

/// TURNED ROUND in the third mend run (it held a regeneration to the pair the offered version was made for): a
/// regeneration targets the pair of the INSTALLED lens, which `lens.check` answers in the two last fields of
/// `Checked`. With a live version or with only an offer, a candidate of the installed pair is offered; one of an older
/// kit or of another apps contract is rolled back and nothing is kept. (A live version of an OLDER pair cannot be
/// made through the real lens, which proposes at its own pair only: the unit test
/// `a_last_good_version_of_an_older_pair_is_compared_by_its_reads_and_actions` proves that case.)
#[test]
fn a_regeneration_holds_its_candidate_to_the_installed_lens_pair_and_rolls_back_any_other_with_nothing_kept() {
    let mut vault = vault();
    let line = line(&mut vault);
    let other = selector(&mut vault);
    let Regenerated::Offered { version: first, .. } = regen(&mut vault, line, "the base view") else { panic!("a first version is offered") };
    let rolled_back = Regenerated::RolledBack { phase: pack_lens_adoption::forms::RegenPhase::Validate, generator: generator::PACK };
    for intent in ["an older kit", "another apps contract"] {
        let before = (versions_in_lens(&mut vault), stored(&mut vault, &kinds::PROPOSER));
        assert_eq!(regen(&mut vault, line, intent), rolled_back, "{intent}: only an offer, held to the installed pair");
        assert_eq!((versions_in_lens(&mut vault), stored(&mut vault, &kinds::PROPOSER), offers(&mut vault).offers.len(), live(&mut vault).version), (before.0, before.1, 1, None), "{intent}: nothing kept, nothing live");
    }
    let first = offered(&mut vault, first);
    selected_by(&mut vault, &other, &first, None);
    for intent in ["an older kit", "another apps contract"] {
        assert_eq!(regen(&mut vault, line, intent), rolled_back, "{intent}: against a live version too");
    }
    let Regenerated::Offered { layout_only: true, .. } = regen(&mut vault, line, "another layout") else { panic!("the installed pair, the same reads: layout only") };
    let Regenerated::Offered { layout_only: false, added: 1, removed: 1, .. } = regen(&mut vault, line, "another filter") else { panic!("the installed pair, other reads: a changed read") };
    assert_eq!(live(&mut vault).version, Some(first.version), "the live version stays");
}

/// lens' fingerprint holds the actions: the same reads behind another action is an outcome of its own. It is not
/// layout only (the verb that adopts in its own act selects nothing, the proposer is refused with
/// `lensadopt.adopt_layout_only` on) and it is not rolled back: someone else selects it.
#[test]
fn a_version_with_the_same_reads_and_another_action_is_offered_as_actions_changed_and_is_selected_by_someone_else() {
    let mut vault = vault();
    let line = line(&mut vault);
    let other = selector(&mut vault);
    set(&mut vault, keys::ADOPT_LAYOUT_ONLY, Value::Bool(true));
    let Regenerated::Offered { version: base, .. } = regen(&mut vault, line, "the base view") else { panic!("offered") };
    let base = offered(&mut vault, base);
    selected_by(&mut vault, &other, &base, None);
    let answer = regen_with(&mut vault, verbs::REGEN_AND_ADOPT, line, "another action");
    let Regenerated::Offered { version, layout_only: false, added: 0, removed: 0, actions_added: 1, actions_removed: 0, .. } = answer else { panic!("offered with one action added: {answer:?}") };
    let open = offers(&mut vault).offers;
    let [offer] = open.as_slice() else { panic!("one open offer: {open:?}") };
    let expected = Comparison::ActionsChanged { added: vec![generator::archive()], removed: Vec::new() };
    assert_eq!((offer.version, offer.layout_only, offer.comparison.clone()), (version, false, Some(expected)), "the comparison made again names the action");
    assert_eq!(live(&mut vault).version, Some(base.version), "nothing was selected");
    let action = Proposed { version, fingerprint: offer.fingerprint };
    assert_ne!(action.fingerprint, base.fingerprint, "another action is another fingerprint");
    let refusal = refused(vault.owner_frame(verbs::SELECT, at(&select_args(&action, Some(base.version))), home()));
    assert_eq!(refusal.word, words::OWN_PROPOSAL, "{refusal}");
    selected_by(&mut vault, &other, &action, Some(base.version));
    assert_eq!(live(&mut vault).version, Some(version), "someone else selects it");
}

#[test]
fn each_slot_regenerates_with_the_generator_that_generator_set_names_for_it_a_text_edit_never_changes_it_and_a_member_does_not_name_it() {
    let mut vault = vault();
    let line = line(&mut vault);
    let (third, calls) = (Slot { pack: Name::new("notes"), view: "third".into() }, |vault: &mut Vault, pack: &Name| rows::<u64>(vault, &generator::calls(pack)));
    generator_set(&mut vault, slot(), Some(generator::PACK));
    generator_set(&mut vault, other_slot(), Some(generator::OTHER_PACK));
    // The intents are saved after the generators were named, and saved again: a text edit never changes the filler.
    for slot in [slot(), other_slot(), third.clone()] {
        intent(&mut vault, slot.clone(), "words that are replaced");
        intent(&mut vault, slot, "the base view");
    }
    let paid_by = |vault: &mut Vault, slot: Slot| -> Regenerated { decode(&done(vault.owner_frame(verbs::REGEN, paid_for(slot, Some(line), Some(10)), home()), &verbs::REGEN).0) };
    let first = paid_by(&mut vault, slot());
    assert!(matches!(&first, Regenerated::Offered { generator, .. } if generator == &generator::PACK), "the answer names the filler that was paid: {first:?}");
    assert_eq!((calls(&mut vault, &generator::PACK), calls(&mut vault, &generator::OTHER_PACK)), (vec![1], Vec::new()), "the first slot's filler ran");
    let second = paid_by(&mut vault, other_slot());
    assert!(matches!(&second, Regenerated::Offered { generator, .. } if generator == &generator::OTHER_PACK), "the answer names the filler that was paid: {second:?}");
    assert_eq!((calls(&mut vault, &generator::PACK), calls(&mut vault, &generator::OTHER_PACK)), (vec![1], vec![1]), "the second slot's filler ran");
    assert_eq!(offers(&mut vault).offers.iter().map(|offer| offer.generator.clone()).collect::<Vec<_>>(), vec![generator::PACK], "every offer names the filler that was paid");
    let refusal = refused(vault.owner_frame(verbs::REGEN, paid_for(third, Some(line), Some(10)), home()));
    assert_eq!(refusal.word, words::NO_GENERATOR, "{refusal}");
    assert!(refusal.why.contains(verbs::GENERATOR_SET.as_str()), "the refusal names the verb that sets one: {refusal}");
    // A member saves an intent and regenerates, and holds no power to name who is paid for it.
    let member = vault.let_in("member", Some(home()));
    let refusal = refused(vault.call(Some(member.key), verbs::GENERATOR_SET, at(&GeneratorArgs { slot: slot(), generator: Some(generator::OTHER_PACK) }), home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "{refusal}");
}
