//! What of the gate (the brief, section 6) holds in a real vault today, and the four tests every pack owes. Each
//! test is named as the sentence it proves. The paths that stage in windows, ask a filler and halve a red batch
//! call the modules of rules whose bodies are ported on other branches: their sentences have no test here yet.

use crate::code_stand_in::{POINTER, REGISTER, RegisterArgs};
use crate::{a_try, base, call_as, change, done_as, elsewhere, hold_of, home, id, owner, pointer, repository, run, status, vault};
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use pack_merge_queue::forms::{CheckOutcome, CheckPhase, Fence, HoldMoved, Moved, ProposalRef, ProposalState, RecordArgs, Recorded, ReuseArgs, Reused, Status, StatusArgs};
use pack_merge_queue::{keys, verbs};
use proofs_host::{Vault, done, refused};

/// The Owner's `queue.review` = `held`: every change waits for a person's landing once its paths are staged.
fn hold_every_change(vault: &mut Vault) {
    done(
        vault.set(None, keys::REVIEW, Value::Text("held".into())),
        &keys::REVIEW,
    );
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
    hold_every_change(&mut vault);
    let member = vault.let_in("a member", Some(home()));
    let entered: Moved = done_as(call_as(&mut vault, &member.key, verbs::ENTER, &change(repository, "a member's change", &[], None), home()));
    run(&mut vault, 8);
    assert_eq!(status(&mut vault, repository).proposals[0].state, ProposalState::HeldForPerson, "the change waits for a person");
    let land = ProposalRef { repository, proposal: entered.proposal };
    refused(call_as(&mut vault, &member.key, verbs::LAND_REVIEWED, &land, home()));
    // Given the landing by name AND the power to record a commit, the member is stopped by the one power left: the
    // pointer's. The commit stands since the queue staged the change, and the refusal names the verb that moves the head.
    vault.give(Holder::person(member.person), None, &[verbs::LAND_REVIEWED, core_pack_api::base::register::Name::new("code.commit.record")], Reach::At(home()));
    let stopped = refused(call_as(&mut vault, &member.key, verbs::LAND_REVIEWED, &land, home()));
    assert!(format!("{} {}", stopped.word, stopped.why).contains("code.pointer.advance"), "the pointer's power is what stops him: {stopped:?}");
    let commits = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str() == "code.commit").count();
    vault.reopen();
    assert_eq!(
        commits, 1,
        "the queue's own step recorded it: only the head's move was refused"
    );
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
    hold_every_change(&mut vault);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    vault.reopen();
    run(&mut vault, 8);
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
    hold_every_change(&mut vault);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[id("a symbol")], None));
    // A batch exists when the outsider reads: the change waited, and the Owner landed it.
    run(&mut vault, 8);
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
