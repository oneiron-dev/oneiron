//! The sentences of the gate (the pack brief, section 6) that the core as it stands lets pass, and the four every
//! pack owes (the guide, part 6). A sentence that cannot pass is NOT PASSED in `NOTES.md`, with its need.

use crate::harness::{INSTRUCTIONS, Vault, elsewhere, heron_counter, home, refusal_of, word_of};
use crate::tap::save_at_the_vault;
use core_vault::log::log_place;
use core_gate::types::CallAnswer;
use core_pack_api::rows::memory::{KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_agent_definitions::forms::{AdmitArgs, Admitted, Definition, DefinitionListed, DefinitionSeen, ForkArgs, GetArgs, ListArgs, MadeFromArgs, MadeSeen, SaveArgs, Saved, SkillRef, SwitchArgs, Switched};
use pack_agent_definitions::{form_key, verbs, version_key, words};
use proofs_host::{decode, done};

fn done_as<T: serde::de::DeserializeOwned>(answer: CallAnswer) -> T {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the act was not applied: {other:?}"),
    }
}

/// Owed 1: installed by the core's verb and one tick, and used: a saved definition reads back whole.
#[test]
fn installed_and_used_with_no_step_by_hand_a_saved_definition_reads_back_whole() {
    let mut vault = Vault::installed();
    let saved = vault.save_new(heron_counter());
    assert_eq!((saved.made.version, saved.widened, saved.tightened), (1, false, false));
    let seen = vault.get(saved.made.definition);
    assert_eq!(seen.fields, heron_counter(), "every field reads back as saved, the seat too: it names none");
    assert_eq!((seen.made, seen.version_id, seen.newest, seen.on, seen.retired, seen.forked_from), (saved.made, saved.version_id, 1, true, false, None));
    // A get, edit, save round trip pins no seat: the next version names none either (the seat in force is
    // `agentdef.seat_of`'s answer, read with `agentdef.default_seat` when the agent runs).
    let edited = Definition { description: "Counts herons at the lake".into(), ..seen.fields };
    let next: Saved = vault.owner(verbs::SAVE, &SaveArgs { definition: Some(saved.made.definition), after: Some(1), fields: edited }, home());
    assert_eq!((next.made.version, vault.get(next.made.definition).fields.seat), (2, None), "the next version names no seat");
    let listed: Vec<DefinitionListed> = vault.owner(verbs::LIST, &ListArgs { words: Some("heron".into()), with_retired: false }, home());
    assert_eq!(listed.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Heron counter"]);
}

/// Owed 2: closed, reopened and ticked, the same definition reads back, once.
#[test]
fn close_reopen_and_tick_give_the_same_definition_once() {
    let mut vault = Vault::installed();
    let saved = vault.save_new(heron_counter());
    let before = vault.get(saved.made.definition);
    vault.reopen();
    vault.ticks(3);
    assert_eq!(vault.get(saved.made.definition), before);
    let listed: Vec<DefinitionListed> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert_eq!(listed.len(), 1, "one definition, not one per open");
}

/// Sentence 6 (and owed 3): a second reader with no Grant at the definition's place gets nothing from
/// `agentdef.get`, `agentdef.list` or `agentdef.made_from`: tried at that place with no power, and at his own place
/// where he holds it.
#[test]
fn a_second_reader_with_no_grant_at_the_definitions_place_gets_nothing_from_get_list_or_made_from() {
    let mut vault = Vault::installed();
    let saved = vault.save_new(heron_counter());
    let definition = saved.made.definition;
    // First: a member AT the place reads it, so the refusals below are for the reach and not for a broken read.
    let at_home = vault.let_in("member at home", Some(home()));
    let seen: DefinitionSeen = done_as(vault.call_as(&at_home.key, verbs::GET, &GetArgs { definition, version: None }, home()));
    assert_eq!(seen.fields.instructions, INSTRUCTIONS);

    let elsewhere_reader = vault.let_in("member elsewhere", Some(elsewhere()));
    for place in [home(), elsewhere()] {
        let get = vault.call_as(&elsewhere_reader.key, verbs::GET, &GetArgs { definition, version: None }, place);
        assert!(matches!(get, CallAnswer::Refused { .. }), "get at {place:?} gives nothing: {get:?}");
        let made = vault.call_as(&elsewhere_reader.key, verbs::MADE_FROM, &MadeFromArgs { definition }, place);
        assert!(matches!(made, CallAnswer::Refused { .. }), "made_from at {place:?} gives nothing: {made:?}");
    }
    let listed: Vec<DefinitionListed> = done_as(vault.call_as(&elsewhere_reader.key, verbs::LIST, &ListArgs { words: None, with_retired: true }, elsewhere()));
    assert!(listed.is_empty(), "list at his own place gives nothing of the home world: {listed:?}");
    assert_eq!(word_of(vault.call_as(&elsewhere_reader.key, verbs::GET, &GetArgs { definition, version: None }, elsewhere())), words::NO_SUCH_DEFINITION.as_str());

    let home_list = vault.call_as(&elsewhere_reader.key, verbs::LIST, &ListArgs { words: None, with_retired: true }, home());
    assert!(matches!(home_list, CallAnswer::Refused { .. }), "list at the home world gives nothing: {home_list:?}");

    // In the same place with no Grant at all: get, list and made_from each give nothing.
    let no_grant = vault.let_in("no grant", None);
    let calls = [
        vault.call_as(&no_grant.key, verbs::GET, &GetArgs { definition, version: None }, home()),
        vault.call_as(&no_grant.key, verbs::LIST, &ListArgs { words: None, with_retired: true }, home()),
        vault.call_as(&no_grant.key, verbs::MADE_FROM, &MadeFromArgs { definition }, home()),
    ];
    for answer in calls {
        assert!(matches!(answer, CallAnswer::Refused { .. }), "a person with no Grant gets nothing: {answer:?}");
    }

    // `made_from` with a `made` row in the vault: the Owner admits from a definition saved at the vault's place (the
    // core's invite path), reads the row there, and a reader with no Grant at that place gets nothing of it.
    let at_vault = save_at_the_vault(&mut vault, heron_counter());
    let admitted: Admitted = vault.owner(verbs::ADMIT, &AdmitArgs { definition: at_vault.made.definition, version: at_vault.made.version }, log_place());
    let of_vault = MadeFromArgs { definition: at_vault.made.definition };
    let owners: Vec<MadeSeen> = vault.owner(verbs::MADE_FROM, &of_vault, log_place());
    assert_eq!(owners.iter().map(|m| m.made).collect::<Vec<_>>(), vec![admitted.agent], "the Owner reads the one made row");
    for reader in [&no_grant.key, &elsewhere_reader.key] {
        let made = vault.call_as(reader, verbs::MADE_FROM, &of_vault, log_place());
        assert!(matches!(made, CallAnswer::Refused { .. }), "a reader with no Grant at the vault's place gets no made row: {made:?}");
    }
}

/// Sentence 7, its first half (and owed 4): erasing a version erases its instructions' document, its name and its
/// fields, with the pack's body switched off. (Its second half, a removed resident's `made` row: NOT PASSED, ADEF-NEW-8.)
#[test]
fn erasing_a_version_erases_its_instructions_document_with_the_pack_switched_off() {
    let mut vault = Vault::installed();
    let saved = vault.save_new(heron_counter());
    assert!(!vault.core_search("herons").is_empty(), "the core's own search finds the version's document");
    let holding = vault.tables_holding(INSTRUCTIONS.as_bytes());
    assert!(!holding.is_empty(), "the words sit in the stored rows before");
    assert!(!holding.iter().any(|t| t.contains("agentdef")), "no second copy in a table of the pack's own: {holding:?}");
    vault.reopen();
    vault.switch_the_pack_off();
    vault.erase(&RowKey::by_id(TABLE_ENTITY, saved.version_id), home());
    assert!(vault.core_search("herons").is_empty(), "after the erase the core's search finds nothing");
    for words in [INSTRUCTIONS.as_bytes(), b"Heron counter".as_slice(), b"naturalist".as_slice()] {
        let holding = vault.tables_holding(words);
        assert!(holding.is_empty(), "rows that still hold {:?}: {holding:?}", String::from_utf8_lossy(words));
    }
}

/// Sentence 5, the half the core lets pass: a Member cannot switch a definition on, and an Owner can. (A spawn
/// refused `agentdef.off` is `agent-dispatch`'s, need G31; an arriving copy of the switch: NOT PASSED.)
#[test]
fn a_member_cannot_switch_a_definition_on_and_an_owner_can() {
    let mut vault = Vault::installed();
    let definition = vault.save_new(heron_counter()).made.definition;
    let member = vault.let_in("member at home", Some(home()));
    let off: Switched = done_as(vault.call_as(&member.key, verbs::SET_OFF, &SwitchArgs { definition }, home()));
    assert!(!off.on, "a member who may save switches it off");
    let refused = refusal_of(vault.call_as(&member.key, verbs::SET_ON, &SwitchArgs { definition }, home()));
    assert!(refused.why.contains(pack_agent_definitions::powers::ENABLE.as_str()), "refused for the power that switches on: {refused:?}");
    assert!(!vault.get(definition).on, "still off");
    let on: Switched = vault.owner(verbs::SET_ON, &SwitchArgs { definition }, home());
    assert!(on.on && vault.get(definition).on, "the Owner switches it on");
}

/// a model list that leaves what the version before names switches the definition off until the Owner's act.
#[test]
fn a_save_makes_a_new_version_and_a_members_widened_model_list_switches_it_off_the_owners_does_not() {
    let mut vault = Vault::installed();
    let first = vault.save_new(heron_counter());
    let definition = first.made.definition;
    let mut narrower = heron_counter();
    narrower.models = vec!["model-a".into()];
    narrower.bound.verbs.pop();
    let second: Saved = vault.owner(verbs::SAVE, &SaveArgs { definition: Some(definition), after: Some(1), fields: narrower.clone() }, home());
    assert_eq!((second.made.version, second.widened, second.tightened), (2, false, true));
    assert!(vault.get(definition).on, "a narrower model list leaves it on");
    let stale = vault.owner_answer(verbs::SAVE, &SaveArgs { definition: Some(definition), after: Some(1), fields: heron_counter() }, home());
    assert_eq!(word_of(stale), words::NOT_THE_NEWEST.as_str());
    let first_again: DefinitionSeen = vault.owner(verbs::GET, &GetArgs { definition, version: Some(1) }, home());
    assert_eq!(first_again.fields.models, heron_counter().models, "version 1 is unchanged");
    assert_eq!(first_again.fields.bound, heron_counter().bound);
    let mut wider = narrower;
    wider.models.push("model-c".into());
    // A model the list before did not name is the Owner's: a member's save of it switches the definition off ...
    let member = vault.let_in("member at home", Some(home()));
    let third: Saved = done_as(vault.call_as(&member.key, verbs::SAVE, &SaveArgs { definition: Some(definition), after: Some(2), fields: wider.clone() }, home()));
    assert!(third.widened && !third.on);
    assert!(!vault.get(definition).on, "a model outside the list before, saved by a member, switches it off");
    // ... and the Owner's own save of it applies when he makes it (old `agent_def/widening.rs`, FIX 4472).
    let _: pack_agent_definitions::forms::Switched = vault.owner(verbs::SET_ON, &SwitchArgs { definition }, home());
    wider.models.push("model-d".into());
    let fourth: Saved = vault.owner(verbs::SAVE, &SaveArgs { definition: Some(definition), after: Some(3), fields: wider }, home());
    assert!(fourth.widened && fourth.on && vault.get(definition).on, "the Owner's widening keeps it on");
}

/// A fork is a copy under a new name that names the version it came from, and it switches nothing on.
#[test]
fn a_fork_names_the_version_it_came_from() {
    let mut vault = Vault::installed();
    let origin = vault.save_new(heron_counter()).made;
    let fork: Saved = vault.owner(verbs::FORK, &ForkArgs { from: origin.definition, version: None, name: "Heron counter, south shore".into() }, home());
    assert_ne!(fork.made.definition, origin.definition);
    let seen = vault.get(fork.made.definition);
    assert_eq!(seen.forked_from, Some(origin));
    assert_eq!(seen.fields.instructions, INSTRUCTIONS);
    assert_eq!(seen.fields.name, "Heron counter, south shore");
}

/// Retire is Memory's archive of every version: nothing new is made from it, it is not saved again or switched on,
/// and a list shows it only when asked for retired ones.
#[test]
fn a_retired_definition_is_archived_and_is_neither_saved_again_nor_switched_on() {
    let mut vault = Vault::installed();
    let definition = vault.save_new(heron_counter()).made.definition;
    let retired: Switched = vault.owner(verbs::RETIRE, &SwitchArgs { definition }, home());
    assert!(retired.retired && !retired.on);
    assert!(vault.core_search("herons").is_empty(), "the archived version is no longer found");
    let listed: Vec<DefinitionListed> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert!(listed.is_empty(), "a plain list leaves it out");
    let save = vault.owner_answer(verbs::SAVE, &SaveArgs { definition: Some(definition), after: Some(1), fields: heron_counter() }, home());
    assert_eq!(word_of(save), words::RETIRED.as_str());
    assert_eq!(word_of(vault.owner_answer(verbs::SET_ON, &SwitchArgs { definition }, home())), words::RETIRED.as_str());
}

/// True when `bytes` holds `part` anywhere.
fn holds(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|w| w == part)
}

/// ADEF-NEW-4 through the Gate's door (the core's pages 14 and 18): a version's form row is written from the
/// version's entity, put in the same act; the erase of the version, with the pack switched off, takes the form row
/// and its lineage (a scan of every stored row); the key it closed stays shut, and the next version's form row
/// lands at a new key.
#[test]
fn a_versions_form_row_is_written_from_the_version_and_goes_with_its_erase_and_the_next_lands_at_a_new_key() {
    let mut vault = Vault::installed();
    let first = vault.save_new(heron_counter());
    let definition = first.made.definition;
    let otters = Definition { skills: vec![SkillRef { name: "otters.count".into(), min_version: None }], ..heron_counter() };
    let second: Saved = vault.owner(verbs::SAVE, &SaveArgs { definition: Some(definition), after: Some(1), fields: otters }, home());
    let form = form_key(&second.made);
    let version = version_key(&second.made);
    let rows = vault.stored_rows();
    vault.reopen();
    assert!(rows.iter().any(|(key, _)| key == &form), "the form row landed");
    let lineage = rows.iter().find(|(key, row)| row.kind == KIND_LINEAGE && holds(&key.key, &form.key));
    let (_, lineage) = lineage.expect("the form row has a lineage: it is written from a source");
    assert!(holds(&lineage.body, &version.key), "the form row names its version's entity as its source");

    vault.switch_the_pack_off();
    vault.erase(&version, home());
    let rows = vault.stored_rows();
    vault.reopen();
    let left: Vec<_> = rows.iter().filter(|(key, row)| key == &form || (row.kind == KIND_LINEAGE && holds(&key.key, &form.key))).map(|(key, _)| key.clone()).collect();
    assert!(left.is_empty(), "the form row and its lineage went with the version: {left:?}");
    let holding = vault.tables_holding(b"otters.count");
    vault.reopen();
    assert!(holding.is_empty(), "no stored row holds the erased version's references: {holding:?}");
    // What stays of it: the erase's mark that keeps its key shut (the core's page 18).
    assert!(rows.iter().any(|(key, _)| key.table.as_str() == "memory.mark" && holds(&key.key, &form.key)), "the form row's key is closed");

    done(vault.owner_answer(core_pack::verbs::SWITCH_ON, &pack_agent_definitions::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_ON);
    let third: Saved = vault.owner(verbs::SAVE, &SaveArgs { definition: Some(definition), after: Some(2), fields: heron_counter() }, home());
    assert_ne!(form_key(&third.made), form, "the next version's form row sits at a new key");
    let seen = vault.get(definition);
    assert_eq!((seen.made.version, seen.fields.skills.len()), (3, 1), "the next version and its form row are read back");
}
