//! The four every pack owes (the guide, part 6).

use crate::harness::{home, notes, open, prepare};
use pack_model_training::forms::{RunRef, RunSeen, Runs};
use pack_model_training::{kinds, verbs};

/// Ruling 6: a run is shown to the one who started it and to an Owner. A member at the same place WITH the power to
/// read (the member preset) who did not start it is told there is no such run, and lists none; its starter reads it.
#[test]
fn a_member_with_the_read_power_who_did_not_start_the_run_does_not_see_it_and_its_starter_does() {
    let mut vault = open();
    let rows = notes(&mut vault, 12, "words of the owner");
    let owners = prepare(&mut vault, rows);
    // Turn off the shipped `train.power.{read,list}` defaults on `member` so members hold only
    // ordinary `train.read` and `train.list` for their own runs.
    for verb in [verbs::READ, verbs::LIST] {
        vault.set_role_power(
            &verb,
            core_pack_api::decls::grant::roles::MEMBER,
            proofs_host::Reach::Vault,
            false,
        );
    }
    let member = vault.let_in("a member at home", Some(home()));
    let owners_read = vault.call_as(&member.key, verbs::READ, &RunRef { run: owners.run }, home());
    vault.deny_held_power(owners_read, &verbs::READ);
    let runs: Runs = proofs_host::decode(&crate::harness::done(vault.call_as(&member.key, verbs::LIST, &(), home()), &verbs::LIST).0);
    assert!(runs.runs.is_empty(), "the member lists no run of the Owner's");
    // Nor a part of its set, by the core's own read of Memory's rows.
    let parts_of = |vault: &mut proofs_host::Vault| -> Vec<_> {
        let parts = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::SET).map(|(key, _)| key).collect();
        vault.reopen();
        parts
    };
    let owners_parts = parts_of(&mut vault);
    assert_eq!(owners_parts.len(), 2);
    for key in &owners_parts {
        let answer = vault.call_as(&member.key, core_pack_api::base::register::Name::new("memory.read_row"), key, home());
        let (output, _) = crate::harness::done(answer, &core_pack_api::base::register::Name::new("memory.read_row"));
        assert_eq!(output, vec![0], "a member is given no part of the Owner's set (the read answers no row)");
    }
    vault.give(core_pack_api::decls::grant::Holder::person(member.person.0), None, &[verbs::PREPARE], core_grant::Reach::At(home()));
    vault.never_ask_for_reversible_work();
    let theirs: Vec<_> = (0..12).map(|i| crate::harness::note(&mut vault, Some(member.key), &format!("a member's own words {i}"))).collect();
    let args = pack_model_training::forms::PrepareArgs { seat: pack_model_training::forms::Seat::Role { role: "chat".into() }, rows: theirs, held_out_permille: 300 };
    let own: pack_model_training::forms::Prepared = proofs_host::decode(&crate::harness::done(vault.call_as(&member.key, verbs::PREPARE, &args, home()), &verbs::PREPARE).0);
    let seen: RunSeen = proofs_host::decode(&crate::harness::done(vault.call_as(&member.key, verbs::READ, &RunRef { run: own.run }, home()), &verbs::READ).0);
    assert_eq!(seen.row.started_by, member.person.0);
    // A SECOND member at the same place, with the read power and Memory's read: the first member's run is not there
    // for her, and the core's own read gives her neither of its two parts (the parts are written SEALED).
    let other = vault.let_in("another member at home", Some(home()));
    let other_read = vault.call_as(&other.key, verbs::READ, &RunRef { run: own.run }, home());
    vault.deny_held_power(other_read, &verbs::READ);
    for id in &seen.row.sets {
        let key = core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(*id));
        let answer = vault.call_as(&other.key, core_pack_api::base::register::Name::new("memory.read_row"), &key, home());
        let (output, _) = crate::harness::done(answer, &core_pack_api::base::register::Name::new("memory.read_row"));
        assert_eq!(output, vec![0], "another member is given no part of a member's set");
    }
    let both: Runs = vault.owner(verbs::LIST, &(), home());
    assert_eq!(both.runs.len(), 2, "the Owner is shown both runs");
}
