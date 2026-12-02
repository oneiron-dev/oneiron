//! The four every pack owes (the guide, part 6).

use crate::harness::{elsewhere, home, notes, open, prepare, refused};
use pack_model_training::forms::{RunRef, RunSeen, RunState, Runs};
use pack_model_training::{kinds, verbs, words};

/// Installed and used with no step by hand.
#[test]
fn installed_by_the_cores_verb_and_a_tick_it_prepares_and_reads_a_run() {
    let mut vault = open();
    let rows = notes(&mut vault, 12, "words for a model");
    let cut = prepare(&mut vault, rows);
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
    assert_eq!((seen.row.state, seen.row.training.hash, seen.row.held_out.hash), (RunState::Prepared, cut.training.hash, cut.held_out.hash));
}

/// Close, reopen and tick: the same run, once.
#[test]
fn after_a_close_a_reopen_and_ticks_the_run_reads_the_same_and_stands_once() {
    let mut vault = open();
    let rows = notes(&mut vault, 12, "words kept over a reopen");
    let cut = prepare(&mut vault, rows);
    let before: RunSeen = vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
    vault.close();
    vault.reopen();
    vault.ticks(2);
    let after: RunSeen = vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
    assert_eq!(before, after);
    let runs: Runs = vault.owner(verbs::LIST, &(), home());
    assert_eq!(runs.runs.len(), 1);
}

/// A second reader who must not see does not see: without the power in the same place, and with it in another.
#[test]
fn a_reader_without_the_power_or_in_another_place_does_not_see_the_run() {
    let mut vault = open();
    let rows = notes(&mut vault, 12, "words of the owner");
    let cut = prepare(&mut vault, rows);
    let stranger = vault.let_in("no grant", None);
    let answer = vault.call_as(&stranger.key, verbs::READ, &RunRef { run: cut.run }, home());
    assert_eq!(refused(answer).word, core_grant::words::MISSING_POWER);
    let away = vault.let_in("a member elsewhere", Some(elsewhere()));
    assert_eq!(refused(vault.call_as(&away.key, verbs::READ, &RunRef { run: cut.run }, elsewhere())).word, words::NO_SUCH_RUN);
    let runs: Runs = proofs_host::decode(&crate::harness::done(vault.call_as(&away.key, verbs::LIST, &(), elsewhere()), &verbs::LIST).0);
    assert!(runs.runs.is_empty());
}

/// An erase reaches everything: an erased row's words leave every stored row, the part of the set cut from it goes,
/// and the run (ids and hashes, no words) stays (the owner's ruling of 30 Nov: a model is not deleted for an erased row).
#[test]
fn an_erase_of_a_cut_row_takes_its_words_and_its_part_of_the_set_and_leaves_the_run() {
    let mut vault = open();
    let mut rows = notes(&mut vault, 11, "plain words");
    let marked = crate::harness::note(&mut vault, None, "zebra-quartz-0451 is erased");
    rows.push(marked.clone());
    let cut = prepare(&mut vault, rows);
    let sets = |vault: &mut proofs_host::Vault| vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::SET).count();
    assert_eq!(sets(&mut vault), 2, "two parts before");
    vault.reopen();
    assert!(!vault.tables_holding(b"zebra-quartz-0451").is_empty(), "the words stand somewhere before the erase");
    vault.reopen();
    vault.erase(&marked, home());
    assert!(vault.tables_holding(b"zebra-quartz-0451").is_empty(), "no stored row holds the words");
    vault.reopen();
    assert_eq!(sets(&mut vault), 1, "the part cut from the erased row went with it");
    vault.reopen();
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
    assert_eq!(seen.row.state, RunState::Prepared, "the run stays");
}

/// `train.cancel` then `train.discard`: the run's row goes, and with it both parts of its set and their bytes.
#[test]
fn a_cancelled_run_is_discarded_with_both_parts_of_its_set() {
    let mut vault = open();
    let rows = notes(&mut vault, 12, "words of a discarded run");
    let cut = prepare(&mut vault, rows);
    let cancelled: pack_model_training::forms::RunOutcome = vault.owner(verbs::CANCEL, &RunRef { run: cut.run }, home());
    assert_eq!(cancelled.state, RunState::Cancelled);
    let discarded: pack_model_training::forms::RunOutcome = vault.owner(verbs::DISCARD, &RunRef { run: cut.run }, home());
    assert_eq!(discarded.state, RunState::Discarded);
    let left: Vec<_> = vault.stored_rows().into_iter().filter(|(_, row)| [kinds::RUN, kinds::SET].contains(&row.kind)).map(|(_, row)| row.kind).collect();
    assert!(left.is_empty(), "nothing of the run stays: {left:?}");
    vault.reopen();
    assert_eq!(refused(vault.owner_answer(verbs::READ, &RunRef { run: cut.run }, home())).word, words::NO_SUCH_RUN);
}

/// Ruling 6: a run is shown to the one who started it and to an Owner. A member at the same place WITH the power to
/// read (the member preset) who did not start it is told there is no such run, and lists none; its starter reads it.
#[test]
fn a_member_with_the_read_power_who_did_not_start_the_run_does_not_see_it_and_its_starter_does() {
    let mut vault = open();
    let rows = notes(&mut vault, 12, "words of the owner");
    let owners = prepare(&mut vault, rows);
    let member = vault.let_in("a member at home", Some(home()));
    assert_eq!(refused(vault.call_as(&member.key, verbs::READ, &RunRef { run: owners.run }, home())).word, words::NO_SUCH_RUN);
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
    assert_eq!(refused(vault.call_as(&other.key, verbs::READ, &RunRef { run: own.run }, home())).word, words::NO_SUCH_RUN);
    for id in &seen.row.sets {
        let key = core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(*id));
        let answer = vault.call_as(&other.key, core_pack_api::base::register::Name::new("memory.read_row"), &key, home());
        let (output, _) = crate::harness::done(answer, &core_pack_api::base::register::Name::new("memory.read_row"));
        assert_eq!(output, vec![0], "another member is given no part of a member's set");
    }
    let both: Runs = vault.owner(verbs::LIST, &(), home());
    assert_eq!(both.runs.len(), 2, "the Owner is shown both runs");
}
