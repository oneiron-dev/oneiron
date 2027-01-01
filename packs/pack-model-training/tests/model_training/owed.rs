use crate::harness::{cut_of, done, home, note, notes, open, prepare};
use core_gate::core_body::part_a::memory::READ_ROW;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::rows::memory::{RecordId, record_key};
use pack_model_training::forms::{Prepared, RunRef, RunSeen, Runs};
use pack_model_training::verbs;
use proofs_host::{LetIn, Vault};

fn hidden_from(vault: &mut Vault, reader: LetIn, run: &RunSeen) {
    let key = RunRef { run: run.run };
    let denied = vault.call_as(&reader.key, verbs::READ, &key, home());
    vault.deny_held_power(denied, &verbs::READ);
    let listed: Runs = vault.done_by(Some(reader.key), verbs::LIST, &(), home());
    assert!(listed.runs.is_empty());
    assert_eq!(run.row.sets.len(), 2);
    for &part in &run.row.sets {
        let row = record_key(RecordId(part));
        let answer = vault.call_as(&reader.key, READ_ROW, &row, home());
        assert_eq!(done(answer, &READ_ROW).0, [0], "the part stays sealed");
    }
}

#[test]
fn a_member_with_the_read_power_who_did_not_start_the_run_does_not_see_it_and_its_starter_does() {
    let mut vault = open();
    let rows = notes(&mut vault, 12, "words of the owner");
    let owner = prepare(&mut vault, rows);
    let seen = vault.owner(verbs::READ, &RunRef { run: owner.run }, home());
    // Remove the role's delegated openings, keeping the ordinary read powers.
    for verb in [verbs::READ, verbs::LIST] {
        vault.set_role_power(&verb, roles::MEMBER, Reach::Vault, false);
    }
    let member = vault.let_in("a member at home", Some(home()));
    hidden_from(&mut vault, member, &seen);
    vault.give(Holder::person(member.person), None, &[verbs::PREPARE], Reach::At(home()));
    vault.never_ask_for_reversible_work();
    let who = Some(member.key);
    let rows = (0..12).map(|i| note(&mut vault, who, &format!("a member's own words {i}"))).collect();
    let own: Prepared = vault.done_by(who, verbs::PREPARE, &cut_of(rows, 300), home());
    let seen: RunSeen = vault.done_by(who, verbs::READ, &RunRef { run: own.run }, home());
    assert_eq!(seen.row.started_by, member.person.0);
    let other = vault.let_in("another member at home", Some(home()));
    hidden_from(&mut vault, other, &seen);
    let both: Runs = vault.owner(verbs::LIST, &(), home());
    assert_eq!(both.runs.len(), 2);
}
