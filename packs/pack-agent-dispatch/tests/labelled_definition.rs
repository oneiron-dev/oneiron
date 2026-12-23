//! A saved version whose models have a name and a line of guidance starts a child like any other.
//! Its agent is named by the digest of the whole version, which dispatch and the Gate each work out
//! again from the answer of `agentdef.get`.

// The real loop's seat and the helpers of `tests/runs`, which uses all of them.
#[allow(dead_code)]
#[path = "runs/seat.rs"]
mod seat;

use core_gate::types::ReceiptEnd;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::people::PersonId;
use pack_agent_definitions::forms::{
    AdmitArgs, Admitted, DefinitionWithEntries, EntryLabel, SaveArgs, Saved,
};
use pack_agent_definitions::verbs as agentdef_verbs;
use pack_agent_dispatch::child_id;
use pack_agent_dispatch::forms::SpawnArgs;
use pack_agent_loop::forms::SeatEnd;
use pack_notes::verbs as note_verbs;
use seat::*;

#[test]
fn a_version_with_named_models_starts_its_own_agent() {
    let script = ScriptedSeat::new();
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
    let save = SaveArgs {
        definition: None,
        after: None,
        fields,
    };
    let saved: Saved = vault.owner(agentdef_verbs::SAVE, &save, place);
    let definition = saved.made.definition;
    let admit = AdmitArgs {
        definition,
        version: 1,
    };
    let admitted: Admitted = vault.owner(agentdef_verbs::ADMIT, &admit, place);
    register_agent_on_executor(&mut vault, admitted.agent);

    let key = Id::of(Purpose::new("dispatch.labelled.test"), &[b"child"]);
    let child = child_id(&vault.owner_person().0, &key);
    let text = "written by the agent of the labelled version";
    let note = note_step("From the child", text, place, SeatEnd::Ended);
    script.script_child(child, vec![note]);
    let spawn = SpawnArgs {
        definition,
        version: Some(1),
        need: Name::new("dispatch.test_need"),
        prompt,
        narrowing: None,
        id: Some(key),
    };
    assert_eq!(start_child(&mut vault, None, &spawn, place).child, child);
    vault.tick_reports(6);
    let agent = Holder::person(PersonId(admitted.agent));
    let mut written = receipts_for(&mut vault, &note_verbs::CREATE);
    written.retain(|r| r.actor == agent);
    let ends: Vec<_> = written.iter().map(|r| &r.end).collect();
    assert_eq!(ends, [&ReceiptEnd::Applied]);
}
