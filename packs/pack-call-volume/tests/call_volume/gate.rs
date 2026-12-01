use core_gate::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::grant::roles::ADMIN;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use pack_call_volume::forms::{
    LabelArgs, Moved, Named, QuestionRef, QuestionRow, QuestionSeen, QuestionState, QuestionsArgs, QuestionsSeen, ReportArgs, Reported,
    Subject, Verdict,
};
use pack_call_volume::{body, declaration, keys, kinds, verbs};
use proofs_host::{Build, Vault, decode};

const TEST: Purpose = Purpose::new("volume.vault_test");

fn place() -> Place {
    core_vault::log::log_place()
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn a_caller(label: &str) -> Id {
    Id::of(TEST, &[label.as_bytes()])
}

fn crossing(caller: Id, tally: u64) -> ReportArgs {
    ReportArgs { subject: Subject::Caller(caller), tally, machine: None, names: vec![Named { name: Subject::Verb(Name::new("notes.note.put")), count: tally }] }
}

fn open_questions(vault: &mut Vault) -> Vec<QuestionSeen> {
    let seen: QuestionsSeen = vault.owner(verbs::QUESTIONS, &QuestionsArgs { open_only: true, count: 0 }, place());
    seen.questions
}

fn is_done(answer: &CallAnswer) -> bool {
    matches!(answer, CallAnswer::Done { .. })
}

/// The stored rows of the pack's table, each read in its form by name, after a close (the vault is reopened).
fn stored_questions(vault: &mut Vault) -> Vec<QuestionRow> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(k, _)| k.table == kinds::TABLE_QUESTION).map(|(_, r)| r.read_in_form::<QuestionRow>().expect("a question reads")).collect()
}

/// Sentence 1, and the half of sentence 4 that holds with no answer in force: the call that crossed returned its
/// answer, one question is open, and a second crossing of the same caller adds a count and no question.
#[test]
fn s1_a_callers_tally_crosses_per_caller_and_is_reported_the_call_answered_and_one_question_open() {
    let mut vault = installed();
    let caller = a_caller("busy agent");
    let below: Reported = vault.owner(verbs::REPORT, &crossing(caller, 999_999), place());
    assert_eq!(below, Reported { question: None, opened: false, crossings: 0 }, "below the threshold nothing is opened");
    let first: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_000_000), place());
    assert_eq!(first, Reported { question: Some(caller), opened: true, crossings: 1 });
    let again: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_200_000), place());
    assert_eq!(again, Reported { question: Some(caller), opened: false, crossings: 2 });
    let open = open_questions(&mut vault);
    assert_eq!(open.len(), 1, "one question for one caller");
    assert_eq!(open[0].row.state, QuestionState::Open);
    assert_eq!(stored_questions(&mut vault).len(), 1, "one stored row: the second crossing wrote no new question");
}

/// The four every pack owes, second: close, reopen and tick give the same result once. The sweep (reversible
/// work, its own job) runs with no ask; with nobody it may name (VOL-ROLE-HOLDERS) the question stays open, once.
#[test]
fn a_close_a_reopen_and_ticks_sweep_the_open_question_again_and_leave_one_question() {
    let mut vault = installed();
    let caller = a_caller("bursty");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(caller, 5_000_000), place());
    let swept = |report: core_gate::tick::TickReport| {
        report.receipts.iter().filter(|r| r.verb == verbs::SWEEP && r.end == core_gate::ReceiptEnd::Applied && r.actor.kind == core_pack_api::decls::grant::HolderKind::Pack && r.outer.is_none()).count()
    };
    let before = swept(vault.tick_after(15_000));
    vault.close();
    vault.reopen();
    let after = swept(vault.tick_after(15_000));
    assert_eq!((before, after), (1, 1), "the job swept once before the close and once after the reopen, with no ask");
    assert!(vault.open_asks().is_empty(), "the sweep asked nobody for a yes");
    let open = open_questions(&mut vault);
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].row.crossings, 1, "a sweep counts nothing again");
}

/// Sentence 6, and the third of the four owed: a Member reads no question; an Admin reads and labels one; an
/// Admin in another place reads none; the stored question holds counts and names and no content of any call.
#[test]
fn s6_a_member_reads_no_question_an_admin_reads_and_labels_one_and_the_row_holds_counts_and_names() {
    let mut vault = installed();
    let caller = a_caller("labelled");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_000_000), place());
    let member = vault.let_in("member", Some(place()));
    assert!(!is_done(&vault.call_as(&member.key, verbs::GET, &QuestionRef { question: caller }, place())), "a member reads no question");
    assert!(!is_done(&vault.call_as(&member.key, verbs::QUESTIONS, &QuestionsArgs::default(), place())));
    let admin = vault.let_in("admin", None);
    vault.give(Holder::person(admin.person), Some(ADMIN), &[], Reach::At(place()));
    let read = vault.call_as(&admin.key, verbs::GET, &QuestionRef { question: caller }, place());
    let CallAnswer::Done { output, .. } = read else { panic!("an admin reads the question: {read:?}") };
    let seen: QuestionSeen = decode(&output);
    assert_eq!(seen.row.subject, Subject::Caller(caller));
    let labelled = vault.call_as(&admin.key, verbs::LABEL, &LabelArgs { question: caller, verdict: Verdict::ABot }, place());
    let CallAnswer::Done { output, .. } = labelled else { panic!("an admin labels the question: {labelled:?}") };
    let moved: Moved = decode(&output);
    assert_eq!(moved.label.map(|l| (l.verdict, l.by)), Some((Verdict::ABot, admin.person.into())));
    let elsewhere = Place::whole_world(Id::of(TEST, &[b"another world"]));
    let admin_elsewhere = vault.let_in("admin elsewhere", None);
    vault.give(Holder::person(admin_elsewhere.person), Some(ADMIN), &[], Reach::At(elsewhere));
    assert!(!is_done(&vault.call_as(&admin_elsewhere.key, verbs::GET, &QuestionRef { question: caller }, elsewhere)), "out of the question's place it is not there");
    let stored = stored_questions(&mut vault);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].names, vec![Named { name: Subject::Verb(Name::new("notes.note.put")), count: 1_000_000 }], "counts and names");
}

/// Sentence 8, its last half: with `volume.on` off no call is treated differently and nothing is asked.
#[test]
fn s8_with_volume_on_off_no_call_is_treated_differently() {
    let mut vault = installed();
    assert!(is_done(&vault.set(None, keys::ON, Value::Bool(false))));
    let r: Reported = vault.owner(verbs::REPORT, &crossing(a_caller("off"), 9_000_000), place());
    assert_eq!(r, Reported { question: None, opened: false, crossings: 0 });
    assert!(open_questions(&mut vault).is_empty());
    assert!(stored_questions(&mut vault).is_empty());
}

/// The fourth of the four owed: an erase of a question takes its row; no stored row of the pack's table is left.
#[test]
fn an_erase_of_a_question_leaves_no_row_of_the_pack() {
    let mut vault = installed();
    let caller = a_caller("erased");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_000_000), place());
    let mut key = caller.to_stored().to_vec();
    key.extend_from_slice(b"/question");
    let key = core_pack_api::rows::store::RowKey::new(kinds::TABLE_QUESTION, key);
    assert_eq!(stored_questions(&mut vault).len(), 1, "the row is there before the erase");
    vault.erase(&key, place());
    assert!(stored_questions(&mut vault).is_empty(), "the erase took the question");
}


/// Doors of the pack's own: `volume.answer` called by hand (even by the Owner, who holds every power) is refused,
/// its answer is read from `tasks` by the pack's own act alone; a label past `volume.outcome.horizon_seconds` is
/// refused naming that key.
#[test]
fn an_answer_by_hand_is_refused_and_a_label_past_its_horizon_names_the_key() {
    let mut vault = installed();
    let caller = a_caller("door");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_000_000), place());
    let by_hand = vault.owner_answer(verbs::ANSWER, &pack_call_volume::forms::AnswerArgs { question: caller }, place());
    let refusal = proofs_host::refused(by_hand);
    assert_eq!(refusal.word, pack_call_volume::words::NOT_OWN_ACT);
    // The horizon set to 0 seconds: the next call is 10 ms after the crossing, past it.
    assert!(is_done(&vault.set(None, keys::OUTCOME_HORIZON_SECONDS, Value::Int(0))));
    let late = proofs_host::refused(vault.owner_answer(verbs::LABEL, &LabelArgs { question: caller, verdict: Verdict::ValidBurst }, place()));
    assert_eq!(late.word, pack_call_volume::words::PAST_HORIZON);
    assert!(late.why.contains(keys::OUTCOME_HORIZON_SECONDS.as_str()), "the refusal names the key: {}", late.why);
}

/// The sweep's cut: one sweep takes at most `volume.sweep.page` open questions (old `CHECK_PAGE`, 256), and a
/// sweep called by hand is cut to the call's place.
#[test]
fn a_sweep_takes_at_most_its_page_of_open_questions() {
    let mut vault = installed();
    for label in ["first", "second", "third"] {
        let _: Reported = vault.owner(verbs::REPORT, &crossing(a_caller(label), 1_000_000), place());
    }
    assert!(is_done(&vault.set(None, keys::SWEEP_PAGE, Value::Int(2))));
    let swept: pack_call_volume::forms::Swept = vault.owner(verbs::SWEEP, &pack_call_volume::forms::SweepArgs {}, place());
    assert_eq!(swept, pack_call_volume::forms::Swept { passed_by_rule: 0, asked: 0, answered: 0, left_open: 2 }, "two of three taken; nobody can be named yet (VOL-ROLE-HOLDERS)");
    let elsewhere = Place::whole_world(Id::of(TEST, &[b"another world"]));
    let swept_elsewhere: pack_call_volume::forms::Swept = vault.owner(verbs::SWEEP, &pack_call_volume::forms::SweepArgs {}, elsewhere);
    assert_eq!(swept_elsewhere.left_open, 0, "no question stands at that place");
}

/// Sentence 8, the owner locked out: the label "a bot" changes no Grant. The core's `grant.show` answers the same
/// bytes before and after it.
#[test]
fn s8_the_answer_a_bot_changes_no_grant() {
    let mut vault = installed();
    let caller = a_caller("a bot");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_000_000), place());
    let grants = |vault: &mut Vault| match vault.owner_answer(Name::new("grant.show"), &(), place()) {
        CallAnswer::Done { output, .. } => output,
        other => panic!("grant.show answers: {other:?}"),
    };
    let before = grants(&mut vault);
    assert!(!before.is_empty(), "the Owner is shown the Grants in force");
    let moved: Moved = vault.owner(verbs::LABEL, &LabelArgs { question: caller, verdict: Verdict::ABot }, place());
    assert_eq!(moved.label.map(|l| l.verdict), Some(Verdict::ABot));
    assert_eq!(grants(&mut vault), before, "no Grant changed");
}
