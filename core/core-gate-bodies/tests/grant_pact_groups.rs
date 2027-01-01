use core_base::register::Name;
use core_gate_bodies::core_body::part_b::vault::ReceiptsScopedAsk;
use core_gate_bodies::{core_body, forms};
use core_pack_api::forms::{FormNames, Walked};
use std::collections::BTreeSet;

// The landed names must stay in this relative order. New slices can add names between them.
const LANDED: &str = "
    memory.put_record memory.put_entity memory.edit_document memory.state_claim
    memory.supersede_claim memory.withdraw_claim memory.derive_batch memory.revert_claim
    memory.archive_claim_checked memory.read_row memory.read_by_kind
    memory.read_by_place memory.read_by_time memory.read_document memory.read_document_at
    memory.search memory.archive memory.restore memory.delete memory.delete_own memory.erase
    memory.delete_picked memory.erase_picked memory.redact memory.read_erase memory.owner_access
    scope.make_room scope.link_room_project scope.add_to_room scope.set_room_role
    scope.remove_from_room scope.leave_room scope.start_thread scope.add_to_thread
    scope.remove_from_thread scope.leave_thread scope.give_contact_scope scope.read_roster
    scope.read_rooms
    setting.read setting.list setting.read_item setting.list_item setting.set setting.clear
    setting.move_mark setting.read_at_row setting.set_at_row setting.clear_at_row
    pack.install pack.replace pack.upgrade pack.accept_upgrade pack.lift_hold pack.switch_off
    pack.switch_on pack.remove pack.list_catalogue pack.list_verbs
    pack.record_verdict pack.give_grant
    project.propose project.dismiss project.start project.draft_revision project.revise
    project.read_seats project.read_parent_chain project.read_root_lead
    schedule.read_due schedule.run_now schedule.arm schedule.disarm
    people.invite people.accept people.accept_invite people.decline people.withdraw_invitation
    people.put_out people.let_back_in people.enrol_key people.bind_own_key people.remove_key
    people.set_recovery_root people.start_way_back people.cancel_way_back
    people.read people.read_own
    grant.give grant.give_role grant.make_owner grant.take_back grant.show grant.resume
    grant.make_pass grant.give_own_data
    machine.show_link machine.redeem machine.answer machine.remove machine.pick_home
    machine.set_residence machine.set_name machine.name_agent machine.read
    machine.publish_key_record machine.activate_key_record machine.retire_key_record
    secret.put secret.use secret.use_paid secret.lend secret.reveal secret.rotate secret.take_back
    secret.erase
    line.open line.read line.give_back line.write_off line.move_issuer
    checkin.answer checkin.let_go checkin.withdraw checkin.give_more_time checkin.object
    checkin.open_asks checkin.own_held_acts checkin.erase_entries checkin.open_sudo
    checkin.write_mode_row
    replica.export replica.export_with_secrets replica.import replica.seal_image
    replica.hand_over_home replica.say_follows replica.no_other_machine_left
    vault.delete vault.erase vault.hand_root_on vault.read vault.receipts
    pack.agents_brought pack.admit_agent pack.admit_agent_of_act
";

#[test]
fn grant_pact_groups() {
    let verbs = core_body::all();
    let mut seen = BTreeSet::new();
    for verb in &verbs {
        let name = &verb.decl.name;
        assert!(seen.insert(name), "duplicate verb: {name}");
    }
    let mut names = verbs.iter().map(|v| v.decl.name.as_str());
    for landed in LANDED.split_whitespace() {
        assert!(
            names.any(|name| name == landed),
            "missing or out of order: {landed}"
        );
    }

    let named: BTreeSet<_> = verbs
        .into_iter()
        .flat_map(|v| [v.decl.input, v.decl.output])
        .collect();
    let mut walked = FormNames::default();
    forms::all(&mut walked);
    assert!(
        walked.twice().is_empty(),
        "duplicate forms: {:?}",
        walked.twice()
    );
    assert_eq!(walked.names(), named);
    let ask = Walked::Form(std::any::type_name::<ReceiptsScopedAsk>());
    assert!(walked.0.contains(&(Name::new("vault.receipts_ask"), ask)));
}
