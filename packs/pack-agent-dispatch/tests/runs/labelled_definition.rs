//! A saved version whose models have a name and a line of guidance starts a child like any other.
//! Its agent is named by the digest of the whole version, which dispatch and the Gate each work out
//! again from the answer of `agentdef.get`.

use crate::seat::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::powers;
use pack_agent_definitions::forms::{DefinitionWithEntries, EntryLabel};
use pack_agent_dispatch::child_id;
use pack_agent_dispatch::forms::SpawnArgs;
use pack_agent_loop::forms::SeatEnd;
use pack_notes::verbs as note_verbs;

#[test]
fn a_version_with_named_models_starts_its_own_agent() {
    let script = ScriptedSeat::default();
    let mut vault = open_vault(script.clone());
    let place = home();
    let prompt = create_note(&mut vault, "Task", "write one note", place);
    let verbs = vec![note_verbs::CREATE, powers::READ];
    let mut fields = definition_fields("resident", verbs, None);
    fields.models = vec!["fixture-ink".into(), "fixture-oak".into()];
    let labels = ["plan", "run"].map(|name| EntryLabel {
        name: name.into(),
        when: format!("Choose {name}"),
    });
    let fields = DefinitionWithEntries::labelled(fields, labels.into()).unwrap();
    let (saved, agent) = save_and_admit(&mut vault, fields, place);
    assert_eq!(saved.made.version, 1);
    let key = Id::of(Purpose::new("dispatch.labelled.test"), &[b"child"]);
    let child = child_id(&vault.owner_person().0, &key);
    let text = "written by the agent of the labelled version";
    let note = note_step("From the child", text, place, SeatEnd::Ended);
    script.script_child(child, vec![note]);
    let spawn = SpawnArgs {
        id: Some(key),
        ..named(&saved.made, &prompt)
    };
    assert_eq!(start_child(&mut vault, None, &spawn, place).child, child);
    vault.tick_reports(6);
    Receipts::read(&vault.stored_rows()).expect(Some(agent), note_verbs::CREATE, 1, &[]);
}
