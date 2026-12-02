//! What of the gate (the brief, section 6) holds in a real vault today, and the four tests every pack owes. Each
//! test is named as the sentence it proves. The paths that stage in windows, ask a filler and halve a red batch
//! call the modules of rules whose bodies are ported on other branches: their sentences have no test here yet.

use crate::code_stand_in::{POINTER, REGISTER, RegisterArgs};
use crate::{a_try, base, call_as, change, done_as, elsewhere, hold_of, home, id, owner, owner_answer, pointer, repository, run, status, vault};
use core_pack_api::rows::scope::Moment;
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_merge_queue::forms::{BatchState, CheckOutcome, CheckPhase, DriveArgs, Driven, Fence, HoldArgs, HoldMoved, HoldRef, Moved, ProposalRef, ProposalState, RecordArgs, Recorded, ReuseArgs, Reused, Status, StatusArgs, Step};
use pack_merge_queue::{PACK, kinds, verbs};
use proofs_host::{done, refused};

const QUEUE_TABLES: [core_pack_api::base::register::Name; 6] = [kinds::PROPOSAL, kinds::BATCH, kinds::VERDICT, kinds::HOLD, kinds::CONTRACT, kinds::PACE];

/// Installed and used with no step by hand, and sentence 1 for one change with no check named (CHOICE[MQ-5]): the
/// change waits for a person; the Owner lands it; the head advances once, expecting the base; green follows at the
/// next ticks, by the queue's own work. The Owner's row "reversible work never asks" stands: without it the
/// queue's call of `code.pointer.advance` is held for a person at every step (need G10; NOT PASSED on the default).
#[test]
fn with_no_check_named_a_change_waits_then_the_owner_lands_it_expecting_the_head_and_green_follows_under_the_owners_row() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let repository = repository(&mut vault);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    assert_eq!(entered.state, ProposalState::Queued, "nothing is staged or landed at the intake");
    run(&mut vault, 3);
    let waiting = status(&mut vault, repository);
    assert_eq!((waiting.proposals.len(), waiting.proposals[0].state, waiting.proposals[0].held_for.clone()), (1, ProposalState::HeldForPerson, vec!["no_check".to_owned()]));
    assert_eq!((waiting.head, waiting.green, pointer(&mut vault, repository, "head").moves), (Some(base()), Some(base()), 1), "the status reads the two real pointers; no head moved while the change waits");

    let landed: Moved = owner(&mut vault, verbs::LAND_REVIEWED, &ProposalRef { repository, proposal: entered.proposal });
    assert_eq!(landed.state, ProposalState::Landed);
    let head = pointer(&mut vault, repository, "head");
    assert_ne!(head.to, base(), "the head names the change's commit");
    assert_eq!(head.moves, 2, "the set-up and one landing");
    assert_eq!(pointer(&mut vault, repository, "green").to, base(), "green is not the landed head");

    let asks = vault.open_asks().len();
    run(&mut vault, 4);
    assert_eq!(vault.open_asks().len(), asks, "the queue's own step asks nobody");
    let green = status(&mut vault, repository);
    assert_eq!((green.proposals[0].state, green.batches[0].state), (ProposalState::Green, BatchState::Green));
    assert_eq!((green.head, green.green), (Some(head.to), Some(head.to)), "green names the landed tree: what a mirror may push");
    assert_eq!(pointer(&mut vault, repository, "green"), crate::code_stand_in::PointerRow { to: head.to, moves: 2 });
}

/// Sentence 4, its second clause: a member holds `queue.enter` by the preset and not the power to land. Given
/// `queue.land_reviewed` by name and not the power of `code.pointer.advance`, the nested advance is judged under
/// the member's Grant too, and the head does not move. The Owner's row "reversible work never asks" stands, so
/// that no hold hides the refusal.
#[test]
fn a_member_with_queue_enter_and_no_power_to_advance_the_pointer_cannot_move_the_head() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let repository = repository(&mut vault);
    let member = vault.let_in("a member", Some(home()));
    let entered: Moved = done_as(call_as(&mut vault, &member.key, verbs::ENTER, &change(repository, "a member's change", &[], None), home()));
    run(&mut vault, 3);
    assert_eq!(status(&mut vault, repository).proposals[0].state, ProposalState::HeldForPerson, "the change waits for a person");
    let land = ProposalRef { repository, proposal: entered.proposal };
    refused(call_as(&mut vault, &member.key, verbs::LAND_REVIEWED, &land, home()));
    // Given the landing by name AND the power to record a commit, the member is stopped by the one power left: the
    // pointer's. The commit was recorded (that power is his), and the refusal names the verb that moves the head.
    vault.give(Holder::person(member.person), None, &[verbs::LAND_REVIEWED, core_pack_api::base::register::Name::new("code.commit.record")], Reach::At(home()));
    let stopped = refused(call_as(&mut vault, &member.key, verbs::LAND_REVIEWED, &land, home()));
    assert!(format!("{} {}", stopped.word, stopped.why).contains("code.pointer.advance"), "the pointer's power is what stops him: {stopped:?}");
    let commits = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str() == "code.commit").count();
    vault.reopen();
    assert_eq!(commits, 1, "the commit was recorded under the member's own Grant: only the head's move was refused");
    run(&mut vault, 3);
    assert_eq!(pointer(&mut vault, repository, "head"), crate::code_stand_in::PointerRow { to: base(), moves: 1 }, "the head did not move");
    assert_eq!(status(&mut vault, repository).proposals[0].state, ProposalState::HeldForPerson);
    // The Owner, who holds every power, lands the same change: the refusals above were the member's Grant.
    let landed: Moved = owner(&mut vault, verbs::LAND_REVIEWED, &land);
    assert_eq!((landed.state, pointer(&mut vault, repository, "head").moves), (ProposalState::Landed, 2));
}

/// Close, reopen and tick with the same result once: the vault is closed after the change entered, after it was
/// landed and after green followed; each pointer moved once for the queue, and more ticks move nothing.
#[test]
fn closed_and_reopened_between_the_intake_the_landing_and_green_each_pointer_moves_once() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let repository = repository(&mut vault);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    vault.reopen();
    run(&mut vault, 3);
    assert_eq!(status(&mut vault, repository).proposals[0].state, ProposalState::HeldForPerson);
    let _: Moved = owner(&mut vault, verbs::LAND_REVIEWED, &ProposalRef { repository, proposal: entered.proposal });
    vault.reopen();
    run(&mut vault, 4);
    let after = status(&mut vault, repository);
    // Both REAL pointers name the one commit the landing recorded, worked out here from the change alone.
    let landed = crate::code_stand_in::commit_id(repository, base(), &[id("change one")]);
    assert_eq!((after.proposals[0].state, after.head, after.green), (ProposalState::Green, Some(landed), Some(landed)));
    assert_eq!((pointer(&mut vault, repository, "head").to, pointer(&mut vault, repository, "green").to), (landed, landed));
    vault.reopen();
    run(&mut vault, 4);
    assert_eq!(status(&mut vault, repository), after, "the same rows after a reopen and more ticks");
    assert_eq!((pointer(&mut vault, repository, "head").moves, pointer(&mut vault, repository, "green").moves), (2, 2), "the set-up and one move each");
    let stored: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == POINTER).collect();
    assert_eq!(stored.len(), 2, "two pointer rows are stored");
}

/// Sentence 6: a reader in another place with the power gets no proposal, no batch, no verdict and no hold; a
/// reader in the same place without the power is refused. (A verdict's log is a record of Memory's: its own test, below, reads it through `memory.read_row`.)
#[test]
fn a_reader_who_may_not_read_the_repositorys_project_gets_no_proposal_no_verdict_and_no_hold_from_queue_status() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let repository = repository(&mut vault);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[id("a symbol")], None));
    // A batch exists when the outsider reads: the change waited, and the Owner landed it.
    run(&mut vault, 3);
    let _: Moved = owner(&mut vault, verbs::LAND_REVIEWED, &ProposalRef { repository, proposal: entered.proposal });
    let a_real_try = a_try(&mut vault, None, "a task");
    let _: HoldMoved = owner(&mut vault, verbs::HOLD_DECLARE, &hold_of(repository, a_real_try, &[id("a symbol")]));
    let _: Recorded = owner(&mut vault, verbs::CHECK_RECORD, &record_args(repository, "a tree", "a try", true));
    let seen = status(&mut vault, repository);
    assert_eq!((seen.proposals.len(), seen.batches.len(), seen.holds.len(), seen.verdicts.len(), seen.head.is_some()), (1, 1, 1, 1, true), "the Owner is shown what the others must not see");

    let outsider = vault.let_in("a member of another world", Some(elsewhere()));
    let theirs: Status = done_as(call_as(&mut vault, &outsider.key, verbs::STATUS, &StatusArgs { repository }, elsewhere()));
    assert_eq!(theirs, Status { head: None, green: None, proposals: vec![], batches: vec![], verdicts: vec![], holds: vec![] });
    refused(call_as(&mut vault, &outsider.key, verbs::STATUS, &StatusArgs { repository }, home()));
    let powerless = vault.let_in("a person with no Grant", None);
    refused(call_as(&mut vault, &powerless.key, verbs::STATUS, &StatusArgs { repository }, home()));
    // A change entered from the other world names a repository its caller is not shown: nothing is written.
    refused(call_as(&mut vault, &outsider.key, verbs::ENTER, &change(repository, "a stranger's change", &[], None), elsewhere()));
    assert_eq!(status(&mut vault, repository).proposals.len(), 1);
}

/// Sentence 6, the reader INSIDE the project: the queue's rows are read by the readers of the repository's row they
/// were written from. A member of the repository's own project holds `queue.status` by the preset; the repository
/// is sealed (the Owner's alone), so the member is not shown it and gets no proposal, no hold and no verdict.
#[test]
fn a_member_of_the_project_who_is_not_shown_the_repository_gets_no_row_of_its_queue_from_queue_status() {
    let mut vault = vault();
    let repository: core_pack_api::base::fingerprint::Id = owner(&mut vault, REGISTER, &RegisterArgs { name: "a sealed repository".into() });
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[id("a symbol")], None));
    let a_real_try = a_try(&mut vault, None, "a task");
    let _: HoldMoved = owner(&mut vault, verbs::HOLD_DECLARE, &hold_of(repository, a_real_try, &[id("a symbol")]));
    let _: Recorded = owner(&mut vault, verbs::CHECK_RECORD, &record_args(repository, "a tree", "a try", true));
    let seen = status(&mut vault, repository);
    assert_eq!((seen.proposals.len(), seen.holds.len(), seen.verdicts.len()), (1, 1, 1), "the Owner is shown the rows");
    let member = vault.let_in("a member", Some(home()));
    let theirs: Status = done_as(call_as(&mut vault, &member.key, verbs::STATUS, &StatusArgs { repository }, home()));
    assert_eq!(theirs, Status { head: None, green: None, proposals: vec![], batches: vec![], verdicts: vec![], holds: vec![] }, "in the project, with the power, and shown nothing");
    // The same member is shown the rows of a repository he may read.
    let open = crate::repository(&mut vault);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(open, "change two", &[], None));
    let shown: Status = done_as(call_as(&mut vault, &member.key, verbs::STATUS, &StatusArgs { repository: open }, home()));
    assert_eq!(shown.proposals.len(), 1, "the reader rule, not the place, is what hid the first");
}

/// A check's log is content, kept as a record of Memory's that is written from the repository's row. Read through
/// the core's own door (`memory.read_row`): the Owner and a member of the project are given the log of a repository
/// they may read; a reader in another place is given none; and the log of a SEALED repository is given to nobody
/// but the Owner, though the member stands in its project.
#[test]
fn a_checks_log_is_a_record_of_memorys_that_only_the_readers_of_its_repository_are_given() {
    use core_gate::core_body::part_a::memory::{READ_ROW, SeenRow};
    use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
    let mut vault = vault();
    let open = repository(&mut vault);
    let sealed: core_pack_api::base::fingerprint::Id = owner(&mut vault, REGISTER, &RegisterArgs { name: "a sealed repository".into() });
    let log_of = |vault: &mut proofs_host::Vault, repository| {
        let recorded: Recorded = owner(vault, verbs::CHECK_RECORD, &record_args(repository, "a tree", "a try", true));
        let row = status(vault, repository).verdicts.into_iter().find(|row| row.verdict == recorded.verdict).expect("the verdict");
        record_key(RecordId(row.log_record.expect("the verdict names its log's record")))
    };
    let (open_log, sealed_log) = (log_of(&mut vault, open), log_of(&mut vault, sealed));
    let read = |vault: &mut proofs_host::Vault, who: Option<&core_secret::KeyHandle>, key: &RowKey, place| -> Option<String> {
        let frame = core_pack_api::ActInput { args: postcard::to_allocvec(key).expect("plain data"), ..core_pack_api::ActInput::default() };
        let answer = match who {
            Some(key) => vault.call(Some(key.clone()), READ_ROW, frame, place),
            None => vault.owner_frame(READ_ROW, frame, place),
        };
        done_as::<Option<SeenRow>>(answer).and_then(|seen| seen.row.read::<RecordBody>()).map(|body| body.text)
    };
    let words = Some("the log of a run's own check".to_owned());
    assert_eq!((read(&mut vault, None, &open_log, home()), read(&mut vault, None, &sealed_log, home())), (words.clone(), words.clone()), "the Owner reads both");
    let member = vault.let_in("a member", Some(home()));
    assert_eq!(read(&mut vault, Some(&member.key), &open_log, home()), words, "a member of the project reads the log of a repository he may read");
    assert_eq!(read(&mut vault, Some(&member.key), &sealed_log, home()), None, "and not the log of a repository he is not shown");
    let outsider = vault.let_in("a member of another world", Some(elsewhere()));
    assert_eq!(read(&mut vault, Some(&outsider.key), &open_log, elsewhere()), None, "a reader in another place is given none");
}

/// Sentence 7, on the rows this build writes (no contract row yet): with the pack's body switched off, the Owner's
/// erase of the repository takes its proposals, its batches, its verdicts and its holds. Every stored row is
/// scanned. A verdict's log is a record of Memory's, written from the repository's row: the scan reads it too.
#[test]
fn an_erase_of_the_repository_takes_its_proposals_batches_verdicts_and_holds_with_the_body_switched_off() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[id("a symbol")], None));
    let a_real_try = a_try(&mut vault, None, "a task");
    let _: HoldMoved = owner(&mut vault, verbs::HOLD_DECLARE, &hold_of(repository, a_real_try, &[id("a symbol")]));
    // A hold that was released before the erase: its row is gone, and what Memory kept of it goes with the erase.
    let released_try = a_try(&mut vault, None, "a task whose hold is released");
    let _: HoldMoved = owner(&mut vault, verbs::HOLD_DECLARE, &hold_of(repository, released_try, &[id("a symbol")]));
    let _: HoldMoved = owner(&mut vault, verbs::HOLD_RELEASE, &HoldRef { repository, held_by_try: released_try.1 });
    let _: Recorded = owner(&mut vault, verbs::CHECK_RECORD, &record_args(repository, "a tree", "a try", true));
    run(&mut vault, 3);
    let _: Moved = owner(&mut vault, verbs::LAND_REVIEWED, &ProposalRef { repository, proposal: entered.proposal });
    let of_the_queue = |vault: &mut proofs_host::Vault| -> Vec<String> {
        let rows = vault.stored_rows().into_iter().filter(|(key, _)| QUEUE_TABLES.contains(&key.table)).map(|(key, _)| key.table.to_string()).collect();
        vault.reopen();
        rows
    };
    let before = of_the_queue(&mut vault);
    for table in [kinds::PROPOSAL, kinds::BATCH, kinds::HOLD, kinds::VERDICT, kinds::PACE] {
        assert!(before.contains(&table.to_string()), "a row of {table} is stored before the erase: {before:?}");
    }
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    // Confirmed and not yet taken on, every row stands; after ONE tick, the first moment the set-up lets a test
    // look, none is left. (That the purge is one commit is not proved: the set-up cannot look inside a tick.)
    vault.erase_confirmed(&RowKey::by_id(TABLE_ENTITY, repository), home());
    assert_eq!(of_the_queue(&mut vault), before, "confirmed and not yet taken on: every row of the queue still stands");
    vault.tick_after(1_000);
    assert_eq!(of_the_queue(&mut vault), Vec::<String>::new(), "no row of the queue is left after the first tick");
    vault.ticks(8);
    let mut left = vault.tables_holding(&repository.to_stored());
    left.sort();
    left.dedup();
    // What still names the repository's id: rows of the core's own and of the stand-in, and Run's row of the
    // queue's ended work, whose bytes are that id (an id, no content: the pack's notes, "what stays").
    assert!(left.iter().all(|table| !table.starts_with("queue.") && !table.starts_with("memory.lineage") && !table.starts_with("memory.entity") && !table.starts_with("memory.index")), "{left:?}");
}

/// Sentence 3, the part the queue's own rows carry: a hold is declared, replaced and released, and a change that
/// names a held symbol enters all the same: a hold refuses nobody. (That the second proposal is STAGED behind the
/// first is the order's rule, proved on values in the crate's own tests; a hold that ends with its try is G89.)
#[test]
fn a_hold_on_symbols_is_declared_replaced_and_released_and_a_change_that_names_a_held_symbol_is_not_refused() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    vault.never_ask_for_reversible_work();
    let (second_try, symbol) = (id("a try nobody opened"), id("a symbol"));
    let first = a_try(&mut vault, None, "the first task");
    let first_try = first.1;
    // WHO HOLDS, proved against the real pack `tasks`: a try that is not the task's open try takes no hold, and a
    // hold names its end (none, or zero, is refused: there is no default).
    let in_word = HoldArgs { held_by_try: second_try, ..hold_of(repository, first, &[symbol]) };
    assert_eq!(refused(owner_answer(&mut vault, verbs::HOLD_DECLARE, &in_word)).word.as_str(), "queue.try_not_held", "a try named in the input proves nothing");
    for until in [None, Some(Moment(0))] {
        let endless = HoldArgs { until, ..hold_of(repository, first, &[symbol]) };
        assert_eq!(refused(owner_answer(&mut vault, verbs::HOLD_DECLARE, &endless)).word.as_str(), "queue.hold_names_no_end");
    }
    let held: HoldMoved = owner(&mut vault, verbs::HOLD_DECLARE, &hold_of(repository, first, &[symbol, id("another symbol")]));
    assert_eq!(held.symbols, 2);
    let again: HoldMoved = owner(&mut vault, verbs::HOLD_DECLARE, &hold_of(repository, first, &[symbol]));
    assert_eq!((again.symbols, status(&mut vault, repository).holds.len()), (1, 1), "declared again, the hold is replaced");
    let second: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "the second try's change", &[symbol], Some(second_try)));
    assert_eq!(second.state, ProposalState::Queued, "a hold refuses nobody");
    assert_eq!(status(&mut vault, repository).proposals[0].made_by_try, None, "a try no task proves is not kept: it changes no order");
    // The Member's preset gives no hold: a hold is declared or released under a Grant that names it.
    let member = vault.let_in("a member", Some(home()));
    let members_try = a_try(&mut vault, Some(&member.key), "a member's task");
    let members_hold = hold_of(repository, members_try, &[symbol]);
    refused(call_as(&mut vault, &member.key, verbs::HOLD_DECLARE, &members_hold, home()));
    vault.give(Holder::person(member.person), None, &[verbs::HOLD_DECLARE, verbs::HOLD_RELEASE], Reach::At(home()));
    // A hold is bound to the one who declared it: a member of the same project neither replaces nor releases it.
    assert_eq!(refused(call_as(&mut vault, &member.key, verbs::HOLD_RELEASE, &HoldRef { repository, held_by_try: first_try }, home())).word.as_str(), "queue.not_ready");
    let the_owners = hold_of(repository, first, &[]);
    assert_eq!(refused(call_as(&mut vault, &member.key, verbs::HOLD_DECLARE, &the_owners, home())).word.as_str(), "queue.try_not_held", "the member does not hold the Owner's try");
    assert_eq!(status(&mut vault, repository).holds[0].symbols, vec![symbol], "the hold stands as its declarer left it");
    let released: HoldMoved = owner(&mut vault, verbs::HOLD_RELEASE, &HoldRef { repository, held_by_try: first_try });
    assert_eq!((released.symbols, status(&mut vault, repository).holds.len()), (0, 0));
    refused(owner_answer(&mut vault, verbs::HOLD_RELEASE, &HoldRef { repository, held_by_try: first_try }));

    // A hold whose declarer is gone has a way out: the Owner clears any hold with `queue.hold.clear`, whose power
    // no preset gives. `queue.hold.release` stays the declarer's alone, the Owner's call included.
    let _: HoldMoved = done_as(call_as(&mut vault, &member.key, verbs::HOLD_DECLARE, &members_hold, home()));
    let of_the_member = HoldRef { repository, held_by_try: members_hold.held_by_try };
    assert_eq!(refused(owner_answer(&mut vault, verbs::HOLD_RELEASE, &of_the_member)).word.as_str(), "queue.not_ready");
    refused(call_as(&mut vault, &member.key, verbs::HOLD_CLEAR, &of_the_member, home()));
    assert_eq!(status(&mut vault, repository).holds.len(), 1, "the member's hold stands");
    let cleared: HoldMoved = owner(&mut vault, verbs::HOLD_CLEAR, &of_the_member);
    assert_eq!((cleared.symbols, status(&mut vault, repository).holds.len()), (0, 0));
}

/// The intake's cases: the same change entered twice is one proposal; only its writer withdraws it; a withdrawn
/// change that no batch listed is queued again by `queue.enter` (the undo the declaration names).
#[test]
fn a_change_is_entered_once_withdrawn_by_its_writer_alone_and_queued_again_by_entering_it_again() {
    let mut vault = vault();
    let repository = repository(&mut vault);
    let args = change(repository, "change one", &[], None);
    let first: Moved = owner(&mut vault, verbs::ENTER, &args);
    let second: Moved = owner(&mut vault, verbs::ENTER, &args);
    assert_eq!((first.proposal, status(&mut vault, repository).proposals.len()), (second.proposal, 1));
    let member = vault.let_in("a member", Some(home()));
    let of_it = ProposalRef { repository, proposal: first.proposal };
    // By the preset a member enters, reads and withdraws: the verb refuses anyone but the one who entered the change.
    vault.never_ask_for_reversible_work();
    assert_eq!(refused(call_as(&mut vault, &member.key, verbs::WITHDRAW, &of_it, home())).word.as_str(), "queue.not_ready");
    // A member's own change: entered and taken back under the preset alone, with no power given by name.
    let members: Moved = done_as(call_as(&mut vault, &member.key, verbs::ENTER, &change(repository, "a member's change", &[], None), home()));
    let taken_back: Moved = done_as(call_as(&mut vault, &member.key, verbs::WITHDRAW, &ProposalRef { repository, proposal: members.proposal }, home()));
    assert_eq!(taken_back.state, ProposalState::Withdrawn);
    let withdrawn: Moved = owner(&mut vault, verbs::WITHDRAW, &of_it);
    assert_eq!(withdrawn.state, ProposalState::Withdrawn);
    run(&mut vault, 3);
    let of_the_first = |vault: &mut proofs_host::Vault| status(vault, repository).proposals.into_iter().find(|row| row.proposal == first.proposal).expect("the first proposal");
    assert_eq!(of_the_first(&mut vault).state, ProposalState::Withdrawn, "a withdrawn change is not driven");
    // Entered again, it takes the NEW arguments: the base, the files, the symbols and the try its writer names now.
    let anew = pack_merge_queue::forms::EnterArgs { base: id("a newer commit"), files: vec![id("another file")], symbols: vec![id("a symbol")], made_by_try: Some(id("a try")), ..args };
    assert_eq!(refused(call_as(&mut vault, &member.key, verbs::ENTER, &anew, home())).word.as_str(), "queue.not_ready", "another holder of queue.enter does not take a withdrawn change from its writer");
    let again: Moved = owner(&mut vault, verbs::ENTER, &anew);
    assert_eq!((again.proposal, again.state), (first.proposal, ProposalState::Queued));
    let row = of_the_first(&mut vault);
    assert_eq!((row.base, row.files, row.symbols, row.made_by_try), (anew.base, anew.files, anew.symbols, None), "the try it names is proved by no task, and is not kept");
}

/// The undo the declaration names for a landing is true, and sentence 8, "data with no copy": the Owner's step
/// with `roll_back_to_green` moves the head back to the commit green names and queues the change again; the
/// rolled-back batch, the change and the commit are still readable, and the change can be landed again.
#[test]
fn a_landing_is_undone_by_a_roll_back_to_green_and_every_commit_and_change_is_still_readable() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let repository = repository(&mut vault);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 3);
    let of_it = ProposalRef { repository, proposal: entered.proposal };
    let _: Moved = owner(&mut vault, verbs::LAND_REVIEWED, &of_it);
    let landed = pointer(&mut vault, repository, "head").to;
    assert_ne!(landed, base());

    let back: Driven = owner(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: true });
    assert_eq!(back.step, Step::RolledBack);
    assert_eq!((pointer(&mut vault, repository, "head").to, pointer(&mut vault, repository, "green").to), (base(), base()), "the head names green's commit again");
    run(&mut vault, 3);
    let after = status(&mut vault, repository);
    assert_eq!((after.head, after.green), (Some(base()), Some(base())), "the status reads the real pointers: both name green's commit");
    assert_eq!(after.batches.iter().map(|batch| (batch.state, batch.landed)).collect::<Vec<_>>(), vec![(BatchState::RolledBack, Some(landed))], "the rolled-back batch is still readable");
    assert_eq!(after.proposals[0].state, ProposalState::HeldForPerson, "the change is queued again and waits as before");
    let commits = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str() == "code.commit").count();
    vault.reopen();
    assert_eq!(commits, 1, "no commit was deleted");

    let again: Moved = owner(&mut vault, verbs::LAND_REVIEWED, &of_it);
    assert_eq!((again.state, pointer(&mut vault, repository, "head").to), (ProposalState::Landed, landed));
    assert_eq!(status(&mut vault, repository).batches.len(), 2, "the second landing is a batch of its own");
}

fn record_args(repository: core_pack_api::base::fingerprint::Id, tree: &str, by_try: &str, proved: bool) -> RecordArgs {
    RecordArgs {
        repository,
        tree: id(tree),
        item: "command:unit".into(),
        phase: CheckPhase::Fast,
        outcome: CheckOutcome::Pass,
        ran_by_try: id(by_try),
        machine: None,
        fence: Fence { name: "a-test-fence".into(), proved },
        environment_names: vec!["PATH".into(), "HOME".into(), "PATH".into()],
        environment_digest: [5; 32],
        reads_world: false,
        log: b"the log of a run's own check".to_vec(),
    }
}

/// Sentence 9, on what a body can prove today: a run records a check; the verdict holds the sorted names of the
/// environment and one digest (the form takes no value). What the caller says of the fence is data, not proof:
/// the row says "not proved" whatever the caller said. The try is the caller's word too (need MQ-N1), so a verdict
/// is bound to its caller: a second caller who names the same try writes a row of his own and not over the first.
/// A recorded check is reused for NO other try while nothing proves a try or a fence: the sentence's "a second run
/// reuses it" is NOT PASSED (MQ-N1, and the runner's proof of a fence).
#[test]
fn a_recorded_check_keeps_names_and_one_digest_is_bound_to_its_caller_and_is_reused_for_no_other_try_while_no_fence_is_proved() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let repository = repository(&mut vault);
    let recorded: Recorded = owner(&mut vault, verbs::CHECK_RECORD, &record_args(repository, "a tree", "the first try", true));
    let seen = status(&mut vault, repository);
    let row = seen.verdicts.iter().find(|row| row.verdict == recorded.verdict).expect("the verdict is stored");
    assert_eq!((row.environment_names.clone(), row.environment_digest, row.inputs, row.log_bytes), (vec!["HOME".to_owned(), "PATH".to_owned()], [5; 32], recorded.inputs, 28));
    assert_eq!((row.ran_by_try, row.outcome, row.stands), (Some(id("the first try")), CheckOutcome::Pass, true));
    assert_eq!(row.fence, Fence { name: "a-test-fence".into(), proved: false }, "the caller said the fence was proved: that is data, and the row does not say so");

    // A member with the power records under the SAME try's name, and a failure: it is a row of his own.
    let member = vault.let_in("a member", Some(home()));
    refused(call_as(&mut vault, &member.key, verbs::CHECK_RECORD, &record_args(repository, "a tree", "the first try", true), home()));
    vault.give(Holder::person(member.person), None, &[verbs::CHECK_RECORD, verbs::CHECK_REUSE], Reach::At(home()));
    let by_member: Recorded = done_as(call_as(&mut vault, &member.key, verbs::CHECK_RECORD, &RecordArgs { outcome: CheckOutcome::Fail, ..record_args(repository, "a tree", "the first try", true) }, home()));
    assert_ne!(by_member.verdict, recorded.verdict, "nobody writes over a peer's verdict by naming the peer's try");
    let both = status(&mut vault, repository).verdicts;
    assert_eq!(both.iter().find(|row| row.verdict == recorded.verdict).map(|row| row.outcome), Some(CheckOutcome::Pass), "the first row stands as it was recorded");

    // No reuse for another try, by anybody, inside the project or outside it.
    let ask = |tree: &str, by_try: &str| ReuseArgs { repository, tree: id(tree), item: "command:unit".into(), phase: CheckPhase::Fast, asked_by_try: id(by_try) };
    let none = Reused { verdict: None, source: None, source_try: None };
    assert_eq!(owner::<_, Reused>(&mut vault, verbs::CHECK_REUSE, &ask("a tree", "the second try")), none, "a check whose fence nothing proved is never reused");
    assert_eq!(done_as::<Reused>(call_as(&mut vault, &member.key, verbs::CHECK_REUSE, &ask("a tree", "the second try"), home())), none);
    let outsider = vault.let_in("a member of another world", Some(elsewhere()));
    vault.give(Holder::person(outsider.person), None, &[verbs::CHECK_REUSE], Reach::At(elsewhere()));
    assert_eq!(refused(call_as(&mut vault, &outsider.key, verbs::CHECK_REUSE, &ask("a tree", "a try of another project"), elsewhere())).word.as_str(), "queue.no_such_row", "a run of another project names no repository of its own place, and gets no reuse");
    assert_eq!(status(&mut vault, repository).verdicts.len(), 2, "no reuse wrote a verdict");
}

/// Sentence 6, in part (against the stand-in for code): `queue.status` proves the caller's sight of the
/// repository's row BEFORE it reads anything, a pointer included. A sealed repository has two pointers and a landed
/// batch. A member of its project holds `queue.status` by the preset and is given the power to read a pointer; the
/// stand-in's own read gives him the pointer, for it asks for no sight of the repository. The queue's status gives
/// him nothing: no pointer, no batch, no proposal.
#[test]
fn queue_status_gives_a_member_who_is_not_shown_a_sealed_repository_neither_its_pointers_nor_its_batch_though_he_may_read_a_pointer() {
    use crate::code_stand_in::{POINTER_ADVANCE, POINTER_READ, PointerAdvanceArgs, PointerAdvanced, PointerReadArgs, PointerRow};
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let repository: core_pack_api::base::fingerprint::Id = owner(&mut vault, REGISTER, &RegisterArgs { name: "a sealed repository".into() });
    for pointer in ["head", "green"] {
        let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: pointer.into(), expected: None, to: base() });
    }
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    // The queue's own work is not shown a sealed repository: the Owner takes the step and lands the change himself.
    let _: Driven = owner(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: false });
    let _: Moved = owner(&mut vault, verbs::LAND_REVIEWED, &ProposalRef { repository, proposal: entered.proposal });
    let seen = status(&mut vault, repository);
    assert_eq!((seen.head.is_some(), seen.green, seen.batches.len(), seen.proposals.len()), (true, Some(base()), 1, 1), "the Owner is shown the two pointers, the batch and the change");

    let member = vault.let_in("a member", Some(home()));
    vault.give(Holder::person(member.person), None, &[POINTER_READ], Reach::At(home()));
    let direct: Option<PointerRow> = done_as(call_as(&mut vault, &member.key, POINTER_READ, &PointerReadArgs { repository, pointer: "head".into() }, home()));
    assert_eq!(direct.map(|row| Some(row.to)), Some(seen.head), "the stand-in's own read gives the member the pointer: it asks for no sight of the repository");
    let theirs: Status = done_as(call_as(&mut vault, &member.key, verbs::STATUS, &StatusArgs { repository }, home()));
    assert_eq!(theirs, Status { head: None, green: None, proposals: vec![], batches: vec![], verdicts: vec![], holds: vec![] }, "the queue's status gives him no pointer and no row: sight of the repository comes first");
}
