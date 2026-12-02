//! The sentences the second reading found not proved, and the rules it found dropped, each proved once through the
//! base host and the real Gate.

use crate::harness::{INSTRUCTIONS, Vault, heron_counter, home, home_world, refusal_of};
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_agent_definitions::forms::{DefinitionListed, DefinitionSeen, ForkArgs, GetArgs, ListArgs, SaveArgs, Saved, SwitchArgs, Switched};
use pack_agent_definitions::{HUB_TAKER, PACK, declaration, powers, verbs, words};
use proofs_host::decode;

fn done_as<T: serde::de::DeserializeOwned>(answer: CallAnswer) -> T {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the act was not applied: {other:?}"),
    }
}

/// The chief's rule 4 (the reading's first HIGH line): a definition lives at its own place. A write called from a
/// wider place is refused with the word that says where to call, and changes no row: the project's people read the
/// same state, at the project, after it.
#[test]
fn a_write_called_from_the_world_on_a_definition_saved_in_a_project_changes_no_row() {
    let mut vault = Vault::installed();
    let project = vault.start_project("Birds", home_world());
    let saved: Saved = vault.owner(verbs::SAVE, &SaveArgs { definition: None, after: None, fields: heron_counter() }, project);
    let definition = saved.made.definition;
    let member = vault.let_in("member of the project", Some(project));
    let before: DefinitionSeen = done_as(vault.call_as(&member.key, verbs::GET, &GetArgs { definition, version: None }, project));
    assert_eq!(before.place, project, "get answers the definition's own place");
    let from_the_world = [
        vault.owner_answer(verbs::SET_OFF, &SwitchArgs { definition }, home()),
        vault.owner_answer(verbs::RETIRE, &SwitchArgs { definition }, home()),
        vault.owner_answer(verbs::SAVE, &SaveArgs { definition: Some(definition), after: Some(1), fields: heron_counter() }, home()),
        vault.owner_answer(verbs::FORK, &ForkArgs { from: definition, version: None, name: "Copy".into() }, home()),
    ];
    for answer in from_the_world {
        let refused = refusal_of(answer);
        assert_eq!(refused.word, words::NOT_AT_ITS_PLACE, "{refused:?}");
    }
    let after: DefinitionSeen = done_as(vault.call_as(&member.key, verbs::GET, &GetArgs { definition, version: None }, project));
    assert_eq!(after, before, "the project's people read the same state after the calls from the world");
    let listed: Vec<DefinitionListed> = done_as(vault.call_as(&member.key, verbs::LIST, &ListArgs::default(), project));
    assert_eq!(listed.len(), 1);
}

/// Sentence 9, as the chief ruled (LEAD-RULING-FILLER-GRANT): on the declaration the vault holds installed, the pack
/// asks nothing but the entry power of the port it fills; no verb leaves the Store, none moves money, none sends a
/// request (so none with a secret).
#[test]
fn the_installed_declaration_asks_nothing_but_the_entry_power_of_the_port_it_fills() {
    let mut vault = Vault::installed();
    vault.close();
    let store = vault.machine.closed_store();
    let (_, row) = core_pack::catalogue::read_row(&store.snapshot(), &PACK).expect("the catalogue reads").expect("the pack is installed");
    let installed = row.declaration(&row.pin_in_force().expect("a pin in force").hash).expect("the installed declaration reads");
    drop(store);
    vault.reopen();
    assert_eq!(installed.pin(), declaration().pin(), "the vault holds the declaration the pack ships");
    let fillers: Vec<_> = installed.verbs.iter().filter(|v| v.fills.as_ref().is_some_and(|f| f.port == HUB_TAKER)).map(|v| v.power.clone()).collect();
    assert_eq!(installed.ports_filled, [HUB_TAKER]);
    assert_eq!(installed.grant_asked.powers.iter().cloned().collect::<Vec<_>>(), fillers, "it asks the entry power of the port it fills, and nothing else");
    assert!(installed.requests.shapes.is_empty(), "no request leaves the vault, with a secret or without");
    assert!(installed.ports_offered.is_empty() && installed.sealed_formats.is_empty(), "no port of its own, no sealed format");
    assert!(installed.verbs.iter().all(|v| v.money.is_none() && v.ports.is_empty() && v.losses.is_empty()), "no money, no port called, no loss");
    assert!(installed.effects.iter().all(|e| !e.guarded), "its one effect is the rows of definitions, unguarded");
}

/// The reading's MED line on the state row after an erase: when the newest version is erased, get and list read the
/// one before, and a save goes on after the count the state row keeps; the models of the erased version are not
/// known, so a member's save switches the definition off until `set_on`.
#[test]
fn after_the_newest_version_is_erased_get_list_and_save_go_on_from_the_one_before() {
    let mut vault = Vault::installed();
    let definition = vault.save_new(heron_counter()).made.definition;
    let mut egrets = heron_counter();
    egrets.instructions = "count the egrets at the south shore".into();
    let second: Saved = vault.owner(verbs::SAVE, &SaveArgs { definition: Some(definition), after: Some(1), fields: egrets }, home());
    vault.switch_the_pack_off();
    vault.erase(&RowKey::by_id(TABLE_ENTITY, second.version_id), home());
    let _ = vault.owner_answer(core_pack::verbs::SWITCH_ON, &PACK, core_vault::log::log_place());
    let seen = vault.get(definition);
    assert_eq!((seen.made.version, seen.newest, seen.fields.instructions.as_str()), (1, 2, INSTRUCTIONS), "get reads the version before");
    let listed: Vec<DefinitionListed> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert_eq!(listed.iter().map(|l| l.newest.version).collect::<Vec<_>>(), [1], "list shows the version before");
    let member = vault.let_in("member at home", Some(home()));
    let third: Saved = done_as(vault.call_as(&member.key, verbs::SAVE, &SaveArgs { definition: Some(definition), after: Some(2), fields: heron_counter() }, home()));
    assert_eq!((third.made.version, third.on), (3, false), "a save goes on, and is off: the erased models are not known");
    assert_eq!(vault.get(definition).made.version, 3);
}

/// Old `agent_def/doors.rs`: an agent's save makes a new definition only, and asserts no fork lineage. The Gate's
/// door tells the body the writer is an agent.
#[test]
fn an_agent_saves_a_new_definition_and_neither_a_new_version_nor_a_fork() {
    let mut vault = Vault::installed();
    let agent = vault.let_in_agent("resident", Some(home()));
    // An agent's act is asked; the Owner confirms it through the real ask, and a body's refusal comes back then.
    let settled = |vault: &mut Vault, answer: CallAnswer| match answer {
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.pop().map(|r| r.word.to_string()),
        CallAnswer::Refused { refusal, .. } => Some(refusal.word.to_string()),
        _ => None,
    };
    let create = vault.call_as(&agent.key, verbs::SAVE, &SaveArgs { definition: None, after: None, fields: heron_counter() }, home());
    assert_eq!(settled(&mut vault, create), None, "an agent's save of a new definition lands");
    let listed: Vec<DefinitionListed> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    let definition = listed.first().expect("the agent's definition is listed").newest.definition;
    let again = vault.call_as(&agent.key, verbs::SAVE, &SaveArgs { definition: Some(definition), after: Some(1), fields: heron_counter() }, home());
    assert_eq!(settled(&mut vault, again).as_deref(), Some(words::AGENT_CREATES_ONLY.as_str()));
    let fork = vault.call_as(&agent.key, verbs::FORK, &ForkArgs { from: definition, version: None, name: "Copy".into() }, home());
    assert_eq!(settled(&mut vault, fork).as_deref(), Some(words::AGENT_CREATES_ONLY.as_str()));
    let person = vault.let_in("member at home", Some(home()));
    let by_a_person: Saved = done_as(vault.call_as(&person.key, verbs::SAVE, &SaveArgs { definition: Some(definition), after: Some(1), fields: heron_counter() }, home()));
    assert_eq!(by_a_person.made.version, 2, "a person saves the next version");
}

/// Sentence 5, the arriving copy, as far as the test set-up carries it: a definition switched off on one machine; the
/// second machine, given the power to save and not the one to switch on, is refused `set_on` for that power; after
/// the exchange it is off on the first machine and not on at the second (which is not shown the row: NOTES.md).
#[test]
fn a_second_machine_without_the_power_to_switch_on_is_refused_and_it_stays_off_on_both() {
    let mut vault = Vault::installed();
    let definition = vault.save_new(heron_counter()).made.definition;
    let _: Switched = vault.owner(verbs::SET_OFF, &SwitchArgs { definition }, home());
    let mut second = vault.pair_a_second_machine();
    let machine = second.this_machine();
    vault.give(machine, None, &[powers::SAVE, powers::READ], Reach::At(home()));
    vault.exchange_with(&mut second);
    let refused = refusal_of(second.as_this_machine(verbs::SET_ON, &SwitchArgs { definition }, home()));
    assert!(refused.why.contains(powers::ENABLE.as_str()), "refused for the power that switches on: {refused:?}");
    vault.exchange_with(&mut second);
    assert!(!vault.get(definition).on, "off on the first machine");
    match second.as_this_machine(verbs::GET, &GetArgs { definition, version: None }, home()) {
        CallAnswer::Done { output, .. } => assert!(!decode::<DefinitionSeen>(&output).on, "off on the second machine"),
        other => assert_eq!(refusal_of(other).word, words::NO_SUCH_DEFINITION, "the second machine is not shown it, and holds nothing on"),
    }
}

/// `agentdef.seat_of`, asked by `agent-dispatch`: declared and answered through the base host. No verb writes a `made`
/// row yet (G6-15), so for an agent of the vault it answers `agentdef.no_such_agent` rather than a guessed mapping.
/// (The door for an agent made from a definition, on, then off, then retired, waits for that writer.)
#[test]
fn seat_of_an_agent_no_definition_names_answers_no_such_agent() {
    let mut vault = Vault::installed();
    let _ = vault.save_new(heron_counter());
    let agent = vault.let_in_agent("resident", Some(home()));
    let agent_id: core_pack_api::base::fingerprint::Id = agent.person.into();
    let answer = vault.owner_answer(verbs::SEAT_OF, &pack_agent_definitions::forms::SeatOfArgs { agent: agent_id }, home());
    assert_eq!(refusal_of(answer).word, words::NO_SUCH_AGENT);
}
