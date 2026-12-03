//! The core's pack tap (landing 70) and this pack, and the keys of a definition's rows that a caller names in a held
//! call (landings 61 and 70), through the base host in a rooted vault.

use crate::harness::{Vault, heron_counter, home, refusal_of};
use core_gate::core_body::part_b::people::WhoIsIn;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{AGENTS_BROUGHT, ActInput, AgentOnScreen};
use pack_agent_definitions::forms::{AdmitArgs, SwitchArgs, Switched};
use pack_agent_definitions::{declaration, form_key, state_key, verbs, version_key, words};
use proofs_host::{decode, done};

/// The tap admits only the agents a declaration brings, named by the Owner's install. This pack brings none: its
/// residents are made from definitions a person saves after the install, which no declaration can name. So an admit
/// lets nobody in and gives no Grant, and its refusal names the need it waits for (ADEF-NEW-6).
#[test]
fn an_admit_from_a_definition_a_person_saved_lets_nobody_in_and_names_the_need_the_tap_leaves_open() {
    let mut vault = Vault::installed();
    let log = core_vault::log::log_place();
    let screen = vault.owner_frame(AGENTS_BROUGHT, ActInput { args: declaration().encode(), ..ActInput::default() }, log.clone());
    let brought: Vec<AgentOnScreen> = decode(&done(screen, &AGENTS_BROUGHT).0);
    assert!(brought.is_empty(), "the pack's declaration brings no agent for the tap to admit: {brought:?}");
    let saved = vault.save_new(heron_counter());
    let roster = |vault: &mut Vault| vault.owner::<_, WhoIsIn>(Name::new("people.read"), &(), log.clone()).people;
    let before = roster(&mut vault);
    let args = AdmitArgs { definition: saved.made.definition, version: None, machine: saved.made.definition, label: "Heron counter".into() };
    let refusal = refusal_of(vault.owner_answer(verbs::ADMIT, &args, home()));
    assert_eq!(refusal.word, words::NOT_BUILT, "{refusal:?}");
    assert!(refusal.why.contains("ADEF-NEW-6") && refusal.why.contains("pack.agent_not_tapped"), "the refusal names the need and the tap's word: {refusal:?}");
    assert_eq!(roster(&mut vault), before, "nobody was let in");
    assert!(vault.open_asks().is_empty(), "no ask was opened");
}

/// The keys this pack publishes name the rows a save writes (a caller names them in `ActInput::binds`): the state
/// row, which a switch changes, the version's entity and its form row.
#[test]
fn the_published_keys_name_the_rows_a_save_writes_and_a_switch_changes_the_state_row() {
    let mut vault = Vault::installed();
    let saved = vault.save_new(heron_counter());
    let state = state_key(&saved.made.definition);
    let body_at = |vault: &mut Vault, key: &RowKey| vault.stored_rows().into_iter().find(|(k, _)| k == key).map(|(_, row)| row.body);
    let on = body_at(&mut vault, &state).expect("the state row stands at the published key");
    for key in [version_key(&saved.made), form_key(&saved.made)] {
        assert!(body_at(&mut vault, &key).is_some(), "a row stands at {key:?}");
    }
    assert_eq!(version_key(&saved.made).key, RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, saved.version_id).key);
    vault.reopen();
    let off: Switched = vault.owner(verbs::SET_OFF, &SwitchArgs { definition: saved.made.definition }, home());
    assert!(!off.on);
    let after = body_at(&mut vault, &state).expect("the state row still stands");
    assert_ne!(after, on, "the switch wrote the row at the published key");
}
