use core_gate::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::grant::roles::ADMIN;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_call_volume::forms::{
    LabelArgs, Moved, Named, QuestionRef, QuestionRow, QuestionSeen, QuestionState, QuestionsArgs, QuestionsSeen, ReportArgs,
    Reported, Subject, SweepArgs, SweepPlace, Swept, Verdict,
};
use pack_call_volume::{body, crossing, declaration, keys, kinds, ladder, outside, question_key, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, refused};

const TEST: Purpose = Purpose::new("volume.vault_test");
const SPEND: Name = Name::new("spend.past_the_line");

fn place() -> Place {
    core_vault::log::log_place()
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// A person of the vault, let in at the place: a report about a caller the reporter's view does not give is no
/// question (old FIX 3520).
fn a_caller(vault: &mut Vault, label: &str) -> Id {
    vault.let_in(label, Some(place())).person.into()
}

/// Every stored row of every table the pack declares, its key and its body, after a close (the vault is reopened).
fn the_packs_rows(vault: &mut Vault) -> Vec<(RowKey, core_pack_api::rows::store::Row)> {
    let tables = [kinds::TABLE_QUESTION, kinds::TABLE_SWEEP_PLACE];
    assert_eq!(declaration().kinds.len(), tables.len(), "every table the pack declares is scanned");
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(k, r)| tables.contains(&k.table) && !r.body.is_empty()).collect()
}

/// How many of the pack's stored rows hold the id's 33 stored bytes: in their key, in their body as stored, or in
/// their body read in its form and written plainly (a stored form need not hold an id's bytes in a row).
fn rows_holding(vault: &mut Vault, id: Id) -> usize {
    let id = id.to_stored();
    let holds = |bytes: &[u8]| bytes.windows(id.len()).any(|w| w == id);
    let plain = |k: &RowKey, row: &core_pack_api::rows::store::Row| -> Vec<u8> {
        if k.table == kinds::TABLE_SWEEP_PLACE {
            postcard::to_allocvec(&row.read_in_form::<SweepPlace>().expect("the sweep's place reads"))
        } else {
            postcard::to_allocvec(&row.read_in_form::<QuestionRow>().expect("a question reads"))
        }
        .expect("plain data")
    };
    the_packs_rows(vault).iter().filter(|(k, row)| holds(&k.key) || holds(&row.body) || holds(&plain(k, row))).count()
}

fn crossing_of(caller: Id, kind: Name, tally: u64) -> ReportArgs {
    ReportArgs { subject: Subject::Caller(caller), kind, tally, machine: None, names: vec![Named { name: Subject::Verb(Name::new("notes.note.put")), count: tally }] }
}

fn crossing(caller: Id, tally: u64) -> ReportArgs {
    crossing_of(caller, crossing::CALLS, tally)
}

fn question(caller: Id) -> QuestionRef {
    QuestionRef { subject: caller, kind: crossing::CALLS }
}

fn open_questions(vault: &mut Vault) -> Vec<QuestionSeen> {
    let seen: QuestionsSeen = vault.owner(verbs::QUESTIONS, &QuestionsArgs { open_only: true, count: 0 }, place());
    seen.questions
}

fn is_done(answer: &CallAnswer) -> bool {
    matches!(answer, CallAnswer::Done { .. })
}

/// The stored rows of the pack's table of questions, each read in its form by name, after a close (the vault is
/// reopened).
fn stored_questions(vault: &mut Vault) -> Vec<QuestionRow> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(k, r)| k.table == kinds::TABLE_QUESTION && !r.body.is_empty()).map(|(_, r)| r.read_in_form::<QuestionRow>().expect("a question reads")).collect()
}

/// A real caller of the vault: a person let in, with a Grant for one verb at the place. Its call is its own, made
/// with its own key through the Gate.
fn a_real_caller(vault: &mut Vault, label: &str) -> (LetIn, Id) {
    let caller = vault.let_in(label, Some(place()));
    vault.give(Holder::person(caller.person), None, &[verbs::QUESTIONS], Reach::At(place()));
    (caller, caller.person.into())
}

/// The caller's own call: the questions at the place, read under its Grant. Its answer, when it is done.
fn the_callers_call(vault: &mut Vault, caller: &LetIn) -> QuestionsSeen {
    match vault.call_as(&caller.key, verbs::QUESTIONS, &QuestionsArgs::default(), place()) {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the caller's call returns its answer, not held, slowed or refused: {other:?}"),
    }
}

/// Sentence 1, in PART (the tally is the reporter's until the core's tally, need G189), and the half of sentence
/// 4 that holds with no answer in force. A real caller makes its call; a crossing of THAT caller is reported; the
/// caller's next call returns its answer while the one question about it is open; a second crossing of the same
/// kind adds a count and no question.
#[test]
fn s1_a_real_callers_crossing_is_reported_its_own_calls_return_their_answers_and_one_question_is_open() {
    let mut vault = installed();
    let (caller, id) = a_real_caller(&mut vault, "busy caller");
    assert!(the_callers_call(&mut vault, &caller).questions.is_empty(), "the caller's call before any crossing");
    let below: Reported = vault.owner(verbs::REPORT, &crossing(id, 999_999), place());
    assert_eq!(below, Reported { question: None, opened: false, crossings: 0 }, "below the threshold nothing is opened");
    let first: Reported = vault.owner(verbs::REPORT, &crossing(id, 1_000_000), place());
    assert_eq!(first, Reported { question: Some(id), opened: true, crossings: 1 });
    // The call's own answer beside the question: done, and it shows the one open question about this caller.
    let after = the_callers_call(&mut vault, &caller);
    assert_eq!(after.questions.iter().map(|q| (q.row.subject.clone(), q.row.state.clone())).collect::<Vec<_>>(), vec![(Subject::Caller(id), QuestionState::Open)]);
    let again: Reported = vault.owner(verbs::REPORT, &crossing(id, 1_200_000), place());
    assert_eq!(again, Reported { question: Some(id), opened: false, crossings: 2 });
    assert_eq!(the_callers_call(&mut vault, &caller).questions.len(), 1, "the caller's call after the second crossing");
    assert_eq!(stored_questions(&mut vault).len(), 1, "one stored row: the second crossing wrote no new question");
}

/// The four every pack owes, second: close, reopen and tick give the same result once. The sweep (reversible
/// work, its own job) runs with no ask; with nobody it may name (VOL-ROLE-HOLDERS) the question stays open, once.
#[test]
fn a_close_a_reopen_and_ticks_sweep_the_open_question_again_and_leave_one_question() {
    let mut vault = installed();
    let caller = a_caller(&mut vault, "bursty");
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

/// Sentence 6, and the third of the four owed: a Member reads no question (the Gate's refusal, by its word); an
/// Admin reads and labels one; an Admin of another place finds none there (the pack's word); the stored question
/// holds counts and names and no content of any call.
#[test]
fn s6_a_member_reads_no_question_an_admin_reads_and_labels_one_and_the_row_holds_counts_and_names() {
    let mut vault = installed();
    let caller = a_caller(&mut vault, "labelled");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_000_000), place());
    let member = vault.let_in("member", Some(place()));
    let no_power = refused(vault.call_as(&member.key, verbs::GET, &question(caller), place()));
    assert_eq!(no_power.word.as_str(), NO_POWER, "a member holds no power to read a question: {no_power:?}");
    assert_eq!(refused(vault.call_as(&member.key, verbs::QUESTIONS, &QuestionsArgs::default(), place())).word.as_str(), NO_POWER);
    let admin = vault.let_in("admin", None);
    vault.give(Holder::person(admin.person), Some(ADMIN), &[], Reach::At(place()));
    let read = vault.call_as(&admin.key, verbs::GET, &question(caller), place());
    let CallAnswer::Done { output, .. } = read else { panic!("an admin reads the question: {read:?}") };
    let seen: QuestionSeen = decode(&output);
    assert_eq!(seen.row.subject, Subject::Caller(caller));
    let labelled = vault.call_as(&admin.key, verbs::LABEL, &LabelArgs { question: question(caller), verdict: Verdict::ABot }, place());
    let CallAnswer::Done { output, .. } = labelled else { panic!("an admin labels the question: {labelled:?}") };
    let moved: Moved = decode(&output);
    assert_eq!(moved.label.map(|l| (l.verdict, l.by)), Some((Verdict::ABot, Some(admin.person.into()))));
    let admin_elsewhere = vault.let_in("admin elsewhere", None);
    vault.give(Holder::person(admin_elsewhere.person), Some(ADMIN), &[], Reach::At(elsewhere()));
    let not_there = refused(vault.call_as(&admin_elsewhere.key, verbs::GET, &question(caller), elsewhere()));
    assert_eq!(not_there.word, words::NO_SUCH_QUESTION, "out of the question's place it is not there");
    let stored = stored_questions(&mut vault);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].names, vec![Named { name: Subject::Verb(Name::new("notes.note.put")), count: 1_000_000 }], "counts and names");
}

/// The Gate's word when the caller holds no power for the verb.
const NO_POWER: &str = "grant.missing_power";

/// Sentence 8, its last half: with `volume.on` off no call is treated differently and nothing is asked.
#[test]
fn s8_with_volume_on_off_no_call_is_treated_differently() {
    let mut vault = installed();
    assert!(is_done(&vault.set(None, keys::ON, Value::Bool(false))));
    let off = a_caller(&mut vault, "off");
    let r: Reported = vault.owner(verbs::REPORT, &crossing(off, 9_000_000), place());
    assert_eq!(r, Reported { question: None, opened: false, crossings: 0 });
    assert!(open_questions(&mut vault).is_empty());
    assert!(stored_questions(&mut vault).is_empty());
}

/// The fourth of the four owed: an erase of a question takes its row; no stored row of the pack's table is left.
#[test]
fn an_erase_of_a_question_leaves_no_row_of_the_pack() {
    let mut vault = installed();
    let caller = a_caller(&mut vault, "erased");
    // What only the question holds: the name of a verb the crossing names, and the subject's id in its key.
    let mut report = crossing(caller, 1_000_000);
    report.names = vec![Named { name: Subject::Verb(Name::new("notes.named_by_the_erased_question")), count: 7 }];
    let _: Reported = vault.owner(verbs::REPORT, &report, place());
    assert_eq!(stored_questions(&mut vault).len(), 1, "the row is there before the erase");
    let before = vault.tables_holding(b"notes.named_by_the_erased_question");
    vault.reopen();
    assert_eq!(before.len(), 1, "the name sits in the question's row and nowhere else: {before:?}");
    vault.erase(&question_key(&caller, &crossing::CALLS), place());
    assert!(stored_questions(&mut vault).is_empty(), "the erase took the question");
    let after = vault.tables_holding(b"notes.named_by_the_erased_question");
    vault.reopen();
    assert_eq!(after, Vec::<String>::new(), "a scan of every stored row finds the name nowhere after the erase");
}

/// Sentence 7: an erase of the caller reaches the questions about it and the sweep's place. A real caller has two
/// questions (two kinds of crossing) and the job sweeps them before the erase; another caller has one; the Owner's
/// erase of the first caller takes both of its questions in the same act and leaves the other's, and after the
/// hearing no stored row of any table of the pack holds the erased caller's id.
#[test]
fn s7_an_erase_of_the_caller_reaches_every_question_about_it_and_no_other() {
    let mut vault = installed();
    let (_, gone) = a_real_caller(&mut vault, "erased caller");
    let (_, stays) = a_real_caller(&mut vault, "another caller");
    // What only the erased caller's questions hold: the name of a verb it alone called.
    let only_its = b"notes.only_the_erased_called";
    let mut its_calls = crossing(gone, 1_000_000);
    its_calls.names = vec![Named { name: Subject::Verb(Name::new("notes.only_the_erased_called")), count: 1_000_000 }];
    let _: Reported = vault.owner(verbs::REPORT, &its_calls, place());
    let _: Reported = vault.owner(verbs::REPORT, &ReportArgs { kind: SPEND, tally: 3, ..its_calls.clone() }, place());
    // The job sweeps the erased caller's two questions: the sweep's place is written after one of them.
    let _ = vault.tick_after(15_000);
    assert_eq!(the_packs_rows(&mut vault).iter().filter(|(k, _)| k.table == kinds::TABLE_SWEEP_PLACE).count(), 1, "the sweep kept its place");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(stays, 1_000_000), place());
    assert_eq!(rows_holding(&mut vault, gone), 2, "before the erase the caller's id stands in the pack's rows (its two questions' keys)");
    assert_eq!(stored_questions(&mut vault).len(), 3, "one question per subject and kind");
    let before = vault.tables_holding(only_its);
    vault.reopen();
    assert_eq!(before.iter().filter(|t| t.starts_with(kinds::TABLE_QUESTION.as_str())).count(), 2, "the name sits in both questions before the erase: {before:?}");
    vault.erase(&RowKey::by_id(TABLE_ENTITY, gone), place());
    let after = vault.tables_holding(only_its);
    vault.reopen();
    assert_eq!(after, Vec::<String>::new(), "a scan of every stored row finds the name nowhere after the erase (before: {before:?})");
    let left: Vec<Subject> = stored_questions(&mut vault).into_iter().map(|q| q.subject).collect();
    assert_eq!(left, vec![Subject::Caller(stays)], "both questions about the erased caller went with it");
    let rows = vault.stored_rows();
    vault.reopen();
    let under_the_caller = rows.iter().filter(|(k, r)| k.table == kinds::TABLE_QUESTION && k.key.starts_with(&gone.to_stored()) && !r.body.is_empty()).count();
    assert_eq!(under_the_caller, 0, "no stored row of the pack is left under the erased caller's id");
    vault.ticks(4);
    assert_eq!(rows_holding(&mut vault, gone), 0, "after the hearing no stored row of any table of the pack holds the id, the sweep's place included");
    let places: Vec<SweepPlace> = the_packs_rows(&mut vault).iter().filter(|(k, _)| k.table == kinds::TABLE_SWEEP_PLACE).map(|(_, r)| r.read_in_form().expect("reads")).collect();
    assert_eq!(places, vec![SweepPlace::default()], "the sweep's place is written back to empty: no fingerprint of a key of the id stays");
    assert_eq!(rows_holding(&mut vault, stays), 1, "the other caller's question stands");
}

/// Sentence 7, its other half (old FIX 3520): a caller's id stands in ANOTHER subject's question (a verb's, which
/// names its callers); the Owner erases that caller the real way; the pack's entry that hears the erase writes
/// the question again without the id. Read again, the question names the other caller alone, and no stored row
/// of the pack holds the erased id. The erased caller was let in BEFORE the pack's install: an erase of a row of a
/// heard kind is told whether or not the pack was told of the row (VOL-HEARD-ERASE, mended in the core).
#[test]
fn s7_an_erase_of_a_caller_takes_its_id_out_of_another_subjects_question_that_names_it() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    let gone: Id = vault.let_in("named and erased", Some(place())).person.into();
    vault.install(&declaration());
    let (_, stays) = a_real_caller(&mut vault, "named and kept");
    let verb = Subject::Verb(Name::new("notes.note.put"));
    let names = vec![Named { name: Subject::Caller(gone), count: 9 }, Named { name: Subject::Caller(stays), count: 5 }];
    let _: Reported = vault.owner(verbs::REPORT, &ReportArgs { subject: verb.clone(), kind: crossing::CALLS, tally: 50_000_000, machine: None, names: names.clone() }, place());
    // A second question that names the caller stands at another place of the vault.
    let far_verb = Subject::Verb(Name::new("notes.note.read"));
    let _: Reported = vault.owner(verbs::REPORT, &ReportArgs { subject: far_verb.clone(), kind: crossing::CALLS, tally: 50_000_000, machine: None, names: names.clone() }, elsewhere());
    let the_question = QuestionRef { subject: verb.id(), kind: crossing::CALLS };
    let before: QuestionSeen = vault.owner(verbs::GET, &the_question, place());
    assert_eq!(before.row.names, names, "the erased caller's id stands in the verb's question before the erase");
    let rows_naming = |vault: &mut Vault, id: Id, count: u64| -> usize {
        let rows = vault.stored_rows();
        vault.reopen();
        rows.iter().filter(|(k, r)| k.table == kinds::TABLE_QUESTION && r.read_in_form::<QuestionRow>().is_ok_and(|q| q.names.contains(&Named { name: Subject::Caller(id), count }))).count()
    };
    assert_eq!(rows_naming(&mut vault, gone, 9), 2, "one at the vault's place, one at another place");
    assert_eq!(rows_naming(&mut vault, stays, 5), 2);
    vault.ticks(4);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, gone), place());
    vault.ticks(4);
    let after: QuestionSeen = vault.owner(verbs::GET, &the_question, place());
    assert_eq!(after.row.names, vec![Named { name: Subject::Caller(stays), count: 5 }], "the question names the other caller alone");
    assert_eq!(after.row.tally, 50_000_000, "the verb's own tally stays");
    assert_eq!(rows_naming(&mut vault, gone, 9), 0, "no stored question names the erased caller, at either place");
    assert_eq!(rows_holding(&mut vault, gone), 0, "no stored row of the pack holds the erased id");
    assert_eq!(rows_naming(&mut vault, stays, 5), 2, "both rows still name the other caller with its own count");
    let far: QuestionSeen = vault.owner(verbs::GET, &QuestionRef { subject: far_verb.id(), kind: crossing::CALLS }, elsewhere());
    assert_eq!(far.row.names, vec![Named { name: Subject::Caller(stays), count: 5 }]);
}

/// Doors of the pack's own: a label past `volume.outcome.horizon_seconds` is refused naming that key; a report at
/// a place the standing question is not inside is refused by a word of the pack's that says where it stands.
#[test]
fn a_label_past_its_horizon_and_a_report_from_another_place_are_refused_by_their_words() {
    let mut vault = installed();
    let caller = a_caller(&mut vault, "door");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_000_000), place());
    let from_elsewhere = refused(vault.owner_answer(verbs::REPORT, &crossing(caller, 1_000_000), elsewhere()));
    assert_eq!(from_elsewhere.word, words::QUESTION_STANDS_ELSEWHERE, "{from_elsewhere:?}");
    // The horizon set to 0 seconds: the next call is 10 ms after the crossing, past it.
    assert!(is_done(&vault.set(None, keys::OUTCOME_HORIZON_SECONDS, Value::Int(0))));
    let late = refused(vault.owner_answer(verbs::LABEL, &LabelArgs { question: question(caller), verdict: Verdict::ValidBurst }, place()));
    assert_eq!(late.word, words::PAST_HORIZON);
    assert!(late.why.contains(keys::OUTCOME_HORIZON_SECONDS.as_str()), "the refusal names the key: {}", late.why);
}

/// What a report takes in: more names than the question keeps are cut to the kept number (old `MAX_NAMED`),
/// never refused; a threshold set to 0 reads as the default (old `verbs/wire_health.rs`; a range is need G207),
/// so a small tally opens nothing; a read answers at most the count asked.
#[test]
fn a_report_with_many_names_is_cut_not_refused_and_a_threshold_of_zero_reads_as_the_default() {
    let mut vault = installed();
    let caller = a_caller(&mut vault, "many names");
    let mut report = crossing(caller, 1_000_000);
    report.names = (0..5_000u64).map(|n| Named { name: Subject::Verb(Name::parse(&format!("notes.verb{n}")).expect("a name")), count: n }).collect();
    let cut: Reported = vault.owner(verbs::REPORT, &report, place());
    assert_eq!(cut, Reported { question: Some(caller), opened: true, crossings: 1 }, "5,000 names are taken in");
    assert!(is_done(&vault.set(None, keys::PER_CALLER, Value::Int(0))));
    let small = a_caller(&mut vault, "small");
    let small: Reported = vault.owner(verbs::REPORT, &crossing(small, 5), place());
    assert_eq!(small, Reported { question: None, opened: false, crossings: 0 }, "a threshold of 0 does not make every report cross");
    let one: QuestionsSeen = vault.owner(verbs::QUESTIONS, &QuestionsArgs { open_only: false, count: u32::MAX }, place());
    assert_eq!((one.questions.len(), one.more), (1, false), "a count past the ceiling in code is read as the ceiling");
    let stored = stored_questions(&mut vault);
    assert_eq!(stored[0].names.len(), 16, "the question keeps volume.question.max_names names");
    assert_eq!(stored[0].names[0].count, 4_999, "the largest counts first");
}

/// The sweep keeps its place (old `CHECK_PAGE`, 256, a page of a loop over every check: FIX 10866): one sweep
/// takes at most `volume.sweep.page` open questions and writes the key of the last one taken; the next sweep
/// starts after it and goes round, so the question behind a full page is taken by the second sweep. A sweep
/// called by hand is cut to the call's place.
#[test]
fn a_sweep_takes_its_page_from_after_the_last_key_swept_so_that_no_open_question_starves() {
    let mut vault = installed();
    let mut keys_in_order: Vec<Vec<u8>> = ["first", "second", "third"]
        .iter()
        .map(|label| {
            let caller = a_caller(&mut vault, label);
            let _: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_000_000), place());
            ladder::sweep_order(&question_key(&caller, &crossing::CALLS).key)
        })
        .collect();
    keys_in_order.sort();
    assert!(is_done(&vault.set(None, keys::SWEEP_PAGE, Value::Int(2))));
    let last_swept = |vault: &mut Vault| -> Vec<Vec<u8>> {
        let rows = vault.stored_rows();
        vault.reopen();
        rows.into_iter().filter(|(k, _)| k.table == kinds::TABLE_SWEEP_PLACE).map(|(_, r)| r.read_in_form::<SweepPlace>().expect("the sweep's place reads").last).collect()
    };
    let swept: Swept = vault.owner(verbs::SWEEP, &SweepArgs {}, place());
    assert_eq!(swept, Swept { passed_by_rule: 0, asked: 0, answered: 0, left_open: 2 }, "two of three taken; nobody can be named yet (VOL-ROLE-HOLDERS)");
    assert_eq!(last_swept(&mut vault), vec![keys_in_order[1].clone()], "the first sweep stopped at the second key");
    let _: Swept = vault.owner(verbs::SWEEP, &SweepArgs {}, place());
    assert_eq!(last_swept(&mut vault), vec![keys_in_order[0].clone()], "the second sweep took the third question and went round to the first");
    let swept_elsewhere: Swept = vault.owner(verbs::SWEEP, &SweepArgs {}, elsewhere());
    assert_eq!(swept_elsewhere.left_open, 0, "no question stands at that place");
    assert_eq!(last_swept(&mut vault).len(), 1, "a sweep that took nothing keeps no place");
}

/// Sentence 8, the owner locked out, in PART (no rung answers "a bot" today: the word is a LABEL): a real caller
/// holds a Grant; the label "a bot" on the question about it changes no Grant (the core's `grant.show` answers
/// the same bytes before and after), and that caller's next call under its Grant returns its answer.
#[test]
fn s8_the_label_a_bot_changes_no_grant_and_the_caller_under_its_grant_calls_again() {
    let mut vault = installed();
    let (caller, id) = a_real_caller(&mut vault, "called a bot");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(id, 1_000_000), place());
    let grants = |vault: &mut Vault| match vault.owner_answer(Name::new("grant.show"), &(), place()) {
        CallAnswer::Done { output, .. } => output,
        other => panic!("grant.show answers: {other:?}"),
    };
    let before = grants(&mut vault);
    assert!(!before.is_empty(), "the Owner is shown the Grants in force");
    assert_eq!(the_callers_call(&mut vault, &caller).questions.len(), 1, "the caller's call before the label");
    let moved: Moved = vault.owner(verbs::LABEL, &LabelArgs { question: question(id), verdict: Verdict::ABot }, place());
    assert_eq!(moved.label.map(|l| l.verdict), Some(Verdict::ABot));
    assert_eq!(grants(&mut vault), before, "no Grant changed");
    let after = the_callers_call(&mut vault, &caller);
    assert_eq!(after.questions[0].row.label.map(|l| l.verdict), Some(Verdict::ABot), "the caller called a bot still calls under its Grant");
}

/// The forms of `tasks` against the real pack, installed beside this one: the ask this pack would send (about a
/// real question about a caller, to the Owner) is taken by `tasks.ask`; its answer reads as this pack's `Asked`; the
/// Owner's answer settles it, and the stored row `tasks.settlement` under the key this pack reads (`<ask>/settlement`)
/// reads in this pack's form and answers the question with the Owner as its source. The sweep itself asks
/// nobody until it can name whom (VOL-ROLE-HOLDERS): sentence 3 stays NOT PASSED.
#[test]
fn the_ask_this_pack_sends_is_taken_by_the_real_tasks_and_its_stored_settlement_reads_in_this_packs_form() {
    use pack_call_volume::forms::tasks::{AskArgs, Asked, SettlementRow};
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(pack_tasks::declaration(), pack_tasks::body()));
    vault.install(&declaration());
    vault.install(&pack_tasks::declaration());
    let project = elsewhere();
    // The ask is about the caller: `tasks` shows it only to one shown that caller. The sweep asks the Owners.
    let owner: Id = vault.owner_person().into();
    let caller = a_caller(&mut vault, "asked about");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_000_000), project);
    let seen: QuestionSeen = vault.owner(verbs::GET, &question(caller), project);
    let spec = ladder::ask_spec(&seen.row, vec![owner]);
    let asked: Asked = vault.owner(pack_tasks::verbs::ASK, &AskArgs { task: None, spec }, project);
    let answer = pack_tasks::forms::AnswerArgs { ask: asked.ask, option: Verdict::ABot.option().to_string(), evidence: Vec::new(), text: None };
    let _: pack_tasks::forms::Answered = vault.owner(pack_tasks::verbs::ANSWER, &answer, project);
    let rows = vault.stored_rows();
    vault.reopen();
    let key = [asked.ask.to_stored().as_slice(), b"/settlement"].concat();
    let (_, row) = rows.iter().find(|(k, _)| k.table == pack_call_volume::outside::TASKS_SETTLEMENT && k.key == key).expect("the settlement stands under <ask>/settlement");
    let settlement: SettlementRow = row.read_in_form().expect("the settlement of tasks reads in this pack's form");
    let state = ladder::after_settlement(&settlement.how, row.stamp.when);
    assert_eq!(state, QuestionState::Answered { verdict: Verdict::ABot, by: pack_call_volume::forms::AnsweredBy::Person(owner), at: row.stamp.when });
}

/// Old FIX 3520 (`still_kept`, `health_crossing_drop_erased_in_write_txn`): a caller is erased the real way; a
/// report whose window still counts it opens no question under its id, and a verb's question it would be named in
/// names the other caller alone. No stored row of the pack holds the erased id.
#[test]
fn a_report_after_the_erase_of_a_caller_opens_no_question_about_it_and_names_it_nowhere() {
    let mut vault = installed();
    let gone = a_caller(&mut vault, "erased, then still counted");
    let stays = a_caller(&mut vault, "still a caller");
    vault.erase(&RowKey::by_id(TABLE_ENTITY, gone), place());
    vault.ticks(4);
    let about_it: Reported = vault.owner(verbs::REPORT, &crossing(gone, 9_000_000), place());
    assert_eq!(about_it, Reported { question: None, opened: false, crossings: 0 }, "no question under the erased id");
    let names = vec![Named { name: Subject::Caller(gone), count: 9 }, Named { name: Subject::Caller(stays), count: 5 }];
    let verb = Subject::Verb(Name::new("notes.note.put"));
    let _: Reported = vault.owner(verbs::REPORT, &ReportArgs { subject: verb.clone(), kind: crossing::CALLS, tally: 50_000_000, machine: None, names }, place());
    let seen: QuestionSeen = vault.owner(verbs::GET, &QuestionRef { subject: verb.id(), kind: crossing::CALLS }, place());
    assert_eq!(seen.row.names, vec![Named { name: Subject::Caller(stays), count: 5 }], "the verb's question names the kept caller alone");
    assert_eq!(rows_holding(&mut vault, gone), 0, "no stored row of the pack holds the erased id");
}

/// A vault with the real `tasks` beside the pack, rooted. `reversible`: the Owner's row "reversible work never
/// asks" is written (the example pack `usher`'s set-up); without it the pack's Grant by name starts at "always ask"
/// and each nested call of the sweep is held for the Owner's confirm.
fn with_tasks(reversible: bool) -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(pack_tasks::declaration(), pack_tasks::body()));
    vault.install(&declaration());
    vault.install(&pack_tasks::declaration());
    if reversible {
        vault.never_ask_for_reversible_work();
    }
    vault
}

/// One tick of the sweep, and the Owner's confirm of every ask it opened with the ticks that resume it.
fn sweep_and_confirm(vault: &mut Vault) {
    let _ = vault.tick_after(15_000);
    for _ in 0..4 {
        let (_, refusals) = vault.confirm_every_open_ask();
        assert!(refusals.is_empty(), "nothing the Owner confirmed is refused: {refusals:?}");
        if vault.open_asks().is_empty() {
            break;
        }
    }
}

/// The open asks of `tasks` that name the person, at the place.
fn asks_open_with(vault: &mut Vault, person: Id) -> Vec<Id> {
    let seen: pack_tasks::forms::TasksSeen = vault.owner(pack_tasks::verbs::LIST, &pack_tasks::forms::ListArgs { asked: Some(person), live_only: true, ..Default::default() }, place());
    seen.tasks.into_iter().map(|(_, t)| t.task).collect()
}

fn the_question(vault: &mut Vault, of: &QuestionRef) -> QuestionRow {
    let seen: QuestionSeen = vault.owner(verbs::GET, of, place());
    seen.row
}

/// Sentence 3 (the Owner step of the role that may answer; the Admin step waits, VOL-ROLE-HOLDERS): with no rule
/// that answers (VOL-GRANT-COVERS, and the typed path G9 not built), the sweep asks ONE question of the real `tasks`
/// of the vault's Owners; the Owner's answer is written on the question with the Owner as its source; the
/// caller's own calls are done meanwhile, none held, slowed or refused.
#[test]
fn s3_one_question_of_tasks_reaches_the_owners_and_their_answer_is_written_with_the_answerer_as_its_source() {
    let mut vault = with_tasks(true);
    let owner: Id = vault.owner_person().into();
    let (caller, id) = a_real_caller(&mut vault, "asked about");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(id, 1_000_000), place());
    sweep_and_confirm(&mut vault);
    let asked = the_question(&mut vault, &question(id));
    let QuestionState::Asked { ask: Some(ask) } = asked.state else { panic!("the sweep asked: {:?}", asked.state) };
    assert_eq!(asks_open_with(&mut vault, owner), vec![ask], "one question of tasks, to the Owner");
    assert!(the_callers_call(&mut vault, &caller).questions.len() == 1, "the caller's call is done while it is asked");
    let answer = pack_tasks::forms::AnswerArgs { ask, option: Verdict::ValidBurst.option().to_string(), evidence: Vec::new(), text: None };
    let _: pack_tasks::forms::Answered = vault.owner(pack_tasks::verbs::ANSWER, &answer, place());
    sweep_and_confirm(&mut vault);
    let answered = the_question(&mut vault, &question(id));
    assert!(
        matches!(answered.state, QuestionState::Answered { verdict: Verdict::ValidBurst, by: pack_call_volume::forms::AnsweredBy::Person(by), .. } if by == owner),
        "answered with the Owner as its source: {:?}",
        answered.state
    );
    assert_eq!(the_callers_call(&mut vault, &caller).questions.len(), 1, "the caller's call after the answer");
}

/// Sentence 4 in a vault: while the Owner's answer is in force, the same kind of crossing writes no new question
/// and adds a count to the row.
#[test]
fn s4_the_same_kind_of_crossing_while_an_answer_is_in_force_writes_no_new_question_and_adds_a_count() {
    let mut vault = with_tasks(true);
    let caller = a_caller(&mut vault, "answered about");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_000_000), place());
    sweep_and_confirm(&mut vault);
    let QuestionState::Asked { ask: Some(ask) } = the_question(&mut vault, &question(caller)).state else { panic!("asked") };
    let answer = pack_tasks::forms::AnswerArgs { ask, option: Verdict::ABot.option().to_string(), evidence: Vec::new(), text: None };
    let _: pack_tasks::forms::Answered = vault.owner(pack_tasks::verbs::ANSWER, &answer, place());
    sweep_and_confirm(&mut vault);
    let answered = the_question(&mut vault, &question(caller));
    assert!(matches!(answered.state, QuestionState::Answered { verdict: Verdict::ABot, .. }));
    let again: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_100_000), place());
    assert_eq!(again, Reported { question: Some(caller), opened: false, crossings: 2 });
    assert_eq!(stored_questions(&mut vault).len(), 1, "no new question");
    assert_eq!(the_question(&mut vault, &question(caller)).state, answered.state, "the answer stands");
}

/// Sentence 5, its `tasks` half: the question is asked; after a close and a reopen one tick sweeps it again (its
/// settlement is read) and the replay asks nothing again: one question of `tasks` stands, the same one.
#[test]
fn s5_after_a_close_and_a_reopen_the_sweep_runs_again_and_leaves_one_question_of_tasks() {
    let mut vault = with_tasks(true);
    let owner: Id = vault.owner_person().into();
    let caller = a_caller(&mut vault, "swept twice");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_000_000), place());
    sweep_and_confirm(&mut vault);
    let first = asks_open_with(&mut vault, owner);
    assert_eq!(first.len(), 1);
    vault.close();
    vault.reopen();
    sweep_and_confirm(&mut vault);
    sweep_and_confirm(&mut vault);
    assert_eq!(asks_open_with(&mut vault, owner), first, "one question of tasks, the same one");
    assert_eq!(the_question(&mut vault, &question(caller)).asks, 1);
}

/// Sentence 7(d) and the lead's ruling on a withdrawal (MED 1), under the Owner's row "reversible work never asks"
/// (under the default policy a nested call of the sweep is held and opens no ask of the Owner's: TAG-N10). A verb's
/// question that names a caller is asked of the Owner; the caller is erased; the entry that hears marks the ask
/// owed a withdrawal over the scrubbed names and calls nothing (one ask stands). The next sweep withdraws it: the
/// row no longer says owed, the question is asked again over the scrubbed names, the first ask is no longer open,
/// ONE ask stands, the count of asks is kept (2), and no row of the pack holds the erased id.
#[test]
fn s7_an_erase_marks_the_ask_that_named_the_caller_owed_and_the_sweep_withdraws_it_leaving_one_ask() {
    let mut vault = with_tasks(true);
    let owner: Id = vault.owner_person().into();
    let gone = a_caller(&mut vault, "named, then erased");
    let stays = a_caller(&mut vault, "named and kept");
    let verb = Subject::Verb(Name::new("notes.note.put"));
    let names = vec![Named { name: Subject::Caller(gone), count: 9 }, Named { name: Subject::Caller(stays), count: 5 }];
    let _: Reported = vault.owner(verbs::REPORT, &ReportArgs { subject: verb.clone(), kind: crossing::CALLS, tally: 50_000_000, machine: None, names }, place());
    let of = QuestionRef { subject: verb.id(), kind: crossing::CALLS };
    sweep_and_confirm(&mut vault);
    let QuestionState::Asked { ask: Some(first) } = the_question(&mut vault, &of).state else { panic!("asked") };
    assert_eq!(asks_open_with(&mut vault, owner), vec![first]);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, gone), place());
    vault.ticks(1);
    let owed = the_question(&mut vault, &of);
    assert_eq!((owed.state.clone(), owed.asks), (QuestionState::Withdrawing { ask: first }, 1), "the hearing marked the ask owed");
    assert_eq!(owed.names, vec![Named { name: Subject::Caller(stays), count: 5 }]);
    assert_eq!(asks_open_with(&mut vault, owner), vec![first], "one ask stands while owed");
    sweep_and_confirm(&mut vault);
    let after = the_question(&mut vault, &of);
    let QuestionState::Asked { ask: Some(second) } = after.state else { panic!("withdrawn, then asked again: {:?}", after.state) };
    assert_ne!(second, first);
    assert_eq!((after.asks, asks_open_with(&mut vault, owner)), (2, vec![second]), "the first withdrawn, one ask stands");
    sweep_and_confirm(&mut vault);
    assert_eq!(asks_open_with(&mut vault, owner), vec![second], "the next sweep sends no other ask");
    assert_eq!(rows_holding(&mut vault, gone), 0, "no stored row of the pack holds the erased id");
}

/// Sentence 7(e): the ask of a question ABOUT a caller is `about` that caller in the real `tasks`. Before the erase
/// it stands in `tasks` and in the Owner's list; the Owner erases the caller with this pack's body switched off; then
/// no stored row of `tasks` or of this pack holds the ask's id (its entity, facts, answers, settlement), the Owner's
/// list holds no ask, no question waits on it, and with the body on again a sweep makes no nested call of `tasks`.
#[test]
fn s7_the_erase_of_a_caller_takes_the_ask_about_it_in_tasks_and_nothing_of_the_pack_waits_on_it() {
    let nested = |vault: &mut Vault| -> usize {
        let rows = vault.stored_rows();
        vault.reopen();
        let receipts = rows.iter().filter(|(k, _)| k.table.as_str() == "gate.receipt").filter_map(|(_, r)| r.read_in_form::<core_gate::types::Receipt>().ok());
        receipts.filter(|r| r.outer.is_some() && r.verb.as_str().starts_with("tasks.")).count()
    };
    let holding = |vault: &mut Vault, id: Id| -> usize {
        let (id, rows) = (id.to_stored(), vault.stored_rows());
        vault.reopen();
        let ours = |k: &RowKey| k.table.as_str().starts_with("tasks.") || [kinds::TABLE_QUESTION, kinds::TABLE_SWEEP_PLACE].contains(&k.table) || k == &RowKey::by_id(TABLE_ENTITY, Id::from_stored(&id).expect("an id"));
        rows.iter().filter(|(k, r)| ours(k) && !r.body.is_empty() && [&k.key, &r.body].iter().any(|b| b.windows(id.len()).any(|w| w == id))).count()
    };
    let mut vault = with_tasks(true);
    let owner: Id = vault.owner_person().into();
    let gone = a_caller(&mut vault, "asked about, then erased");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(gone, 1_000_000), place());
    let before = nested(&mut vault);
    let _ = vault.tick_after(15_000);
    assert_eq!(nested(&mut vault), before + 1, "the sweep's one nested call: the ask");
    let QuestionState::Asked { ask: Some(ask) } = the_question(&mut vault, &question(gone)).state else { panic!("asked") };
    assert_eq!(asks_open_with(&mut vault, owner), vec![ask], "the ask stands in tasks and in the Owner's list");
    assert!(holding(&mut vault, ask) >= 2, "the ask's entity and its facts stand, and the question names it");
    let off = core_pack::verbs::SWITCH_OFF;
    proofs_host::done(vault.owner_answer(off.clone(), &pack_call_volume::PACK, place()), &off);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, gone), place());
    assert_eq!(holding(&mut vault, ask), 0, "no stored row holds the ask, an answer or a settlement of it");
    assert!(asks_open_with(&mut vault, owner).is_empty(), "the Owner's list holds no ask");
    let waits = |q: &QuestionRow| matches!(q.state, QuestionState::Asked { ask: Some(a) } | QuestionState::Withdrawing { ask: a } if a == ask);
    assert!(!stored_questions(&mut vault).iter().any(waits), "no question of the pack waits on the ask");
    let on = core_pack::verbs::SWITCH_ON;
    let answer = vault.owner_answer(on.clone(), &pack_call_volume::PACK, place());
    vault.done_or_confirmed(answer, &on);
    let before = nested(&mut vault);
    let after = vault.tick_after(15_000);
    assert!(after.receipts.iter().any(|r| r.verb == verbs::SWEEP), "the sweep ran");
    assert_eq!(nested(&mut vault), before, "a sweep after the erase calls tasks for nothing");
    assert_eq!(rows_holding(&mut vault, gone), 0, "no stored row of the pack holds the erased id");
}

/// The lead's ruling on a HELD withdrawal (MED 1), in a vault: the first ask is made under the Owner's row
/// "reversible work never asks"; the erase marks the ask owed; the Owner then writes that row back to "always
/// ask", so the sweep's nested withdrawal is held. Two sweeps later the question is still owed, ONE ask stands
/// and no second ask went out (the entry that hears called nothing; the sweep waited on the held withdrawal).
#[test]
fn s7_a_held_withdrawal_leaves_the_ask_owed_and_one_ask_standing_and_sends_no_second_ask() {
    use core_checkin::{Author, Mode, ModeRow, Subject as About, Whom, classes as checkin_classes, mode_row_id};
    use core_gate::core_body::part_b::checkin::{self as checkin_verbs, ModeChange};
    let mut vault = with_tasks(true);
    let owner = vault.owner_person();
    let gone = a_caller(&mut vault, "named, then erased");
    let stays = a_caller(&mut vault, "named and kept");
    let verb = Subject::Verb(Name::new("notes.note.put"));
    let names = vec![Named { name: Subject::Caller(gone), count: 9 }, Named { name: Subject::Caller(stays), count: 5 }];
    let _: Reported = vault.owner(verbs::REPORT, &ReportArgs { subject: verb.clone(), kind: crossing::CALLS, tally: 50_000_000, machine: None, names }, place());
    let of = QuestionRef { subject: verb.id(), kind: crossing::CALLS };
    sweep_and_confirm(&mut vault);
    let QuestionState::Asked { ask: Some(first) } = the_question(&mut vault, &of).state else { panic!("asked") };
    let (about, whom, author) = (About::Class(checkin_classes::REVERSIBLE_WORK), Whom::Everyone, Author::PolicyHolder(owner));
    let row = ModeRow { id: mode_row_id(&about, &Reach::Vault, &whom, &author), about, at: Reach::Vault, whom, mode: Mode::AlwaysAsk, author };
    vault.erase(&RowKey::by_id(TABLE_ENTITY, gone), place());
    vault.ticks(1);
    assert_eq!(the_question(&mut vault, &of).state, QuestionState::Withdrawing { ask: first }, "the hearing marked the ask owed");
    let written = vault.owner_answer(checkin_verbs::WRITE_MODE_ROW, &ModeChange::Put(row), place());
    vault.done_or_confirmed(written, &checkin_verbs::WRITE_MODE_ROW);
    let ticks = [vault.tick_after(15_000), vault.tick_after(15_000)];
    let sweeps_held = ticks.iter().flat_map(|t| t.receipts.iter()).filter(|r| r.verb == verbs::SWEEP && r.end == core_gate::ReceiptEnd::Held).count();
    assert!(sweeps_held >= 1, "the sweep's act waited on its held withdrawal");
    let held = the_question(&mut vault, &of);
    assert_eq!((held.state, held.asks), (QuestionState::Withdrawing { ask: first }, 1), "still owed while the withdrawal is held");
    assert_eq!(asks_open_with(&mut vault, owner.into()), vec![first], "one ask stands and no second went out");
}

/// The lead's ruling on a new check (MED 2, old `Superseded { question, unit }`), in a vault under the Owner's row:
/// a verb's question is asked of the Owner; a covered crossing brings a caller not named before; the ask's id stays
/// on the row, owed, and the count stays; the next sweep withdraws it and only then asks the new question (one ask
/// stands, `asks` 2). A third new caller: the second ask is withdrawn and no third goes out (`ASKS_AT_MOST`).
#[test]
fn a_caller_not_named_before_keeps_the_ask_owed_until_the_sweep_withdraws_it_and_no_third_ask_goes_out() {
    let mut vault = with_tasks(true);
    let owner: Id = vault.owner_person().into();
    let callers = [a_caller(&mut vault, "first"), a_caller(&mut vault, "second"), a_caller(&mut vault, "third")];
    let verb = Subject::Verb(Name::new("notes.note.put"));
    let report = |who: Id| ReportArgs { subject: verb.clone(), kind: crossing::CALLS, tally: 50_000_000, machine: None, names: vec![Named { name: Subject::Caller(who), count: 9 }] };
    let of = QuestionRef { subject: verb.id(), kind: crossing::CALLS };
    let _: Reported = vault.owner(verbs::REPORT, &report(callers[0]), place());
    sweep_and_confirm(&mut vault);
    let QuestionState::Asked { ask: Some(first) } = the_question(&mut vault, &of).state else { panic!("asked") };
    let _: Reported = vault.owner(verbs::REPORT, &report(callers[1]), place());
    let owed = the_question(&mut vault, &of);
    assert_eq!((owed.state, owed.asks), (QuestionState::Withdrawing { ask: first }, 1), "the ask's id stays, owed, and the count stays");
    assert_eq!(asks_open_with(&mut vault, owner), vec![first], "one ask stands until the sweep");
    sweep_and_confirm(&mut vault);
    let QuestionState::Asked { ask: Some(second) } = the_question(&mut vault, &of).state else { panic!("asked anew") };
    assert_eq!(asks_open_with(&mut vault, owner), vec![second], "the first withdrawn, one ask stands");
    let _: Reported = vault.owner(verbs::REPORT, &report(callers[2]), place());
    sweep_and_confirm(&mut vault);
    sweep_and_confirm(&mut vault);
    let last = the_question(&mut vault, &of);
    assert_eq!((last.state, last.asks), (QuestionState::Open, 2), "withdrawn, and no third ask: left to a label");
    assert!(asks_open_with(&mut vault, owner).is_empty(), "no ask stands");
}

/// The second LOW: a report naming a row of `memory.entity` that is no person (a task of `tasks`) opens no
/// question and names it nowhere.
#[test]
fn a_report_naming_a_tasks_id_opens_no_question() {
    let mut vault = with_tasks(true);
    let owner: Id = vault.owner_person().into();
    let caller = a_caller(&mut vault, "a real caller");
    let _: Reported = vault.owner(verbs::REPORT, &crossing(caller, 1_000_000), place());
    sweep_and_confirm(&mut vault);
    let task = asks_open_with(&mut vault, owner)[0];
    let about_a_task: Reported = vault.owner(verbs::REPORT, &crossing(task, 9_000_000), place());
    assert_eq!(about_a_task, Reported { question: None, opened: false, crossings: 0 }, "a task's id is no caller");
}

/// A verb's question asked of the Owner on behalf of `first`, in a vault under the Owner's row: answers the vault,
/// the Owner, the question and the ask that stands.
fn a_verbs_question_asked(callers: &[&str]) -> (Vault, Id, Vec<Id>, QuestionRef, Id) {
    let mut vault = with_tasks(true);
    let owner: Id = vault.owner_person().into();
    let ids: Vec<Id> = callers.iter().map(|label| a_caller(&mut vault, label)).collect();
    let of = QuestionRef { subject: Subject::Verb(Name::new("notes.note.put")).id(), kind: crossing::CALLS };
    let _: Reported = vault.owner(verbs::REPORT, &a_verbs_report(ids[0]), place());
    sweep_and_confirm(&mut vault);
    let QuestionState::Asked { ask: Some(ask) } = the_question(&mut vault, &of).state else { panic!("asked") };
    (vault, owner, ids, of, ask)
}

fn a_verbs_report(who: Id) -> ReportArgs {
    let names = vec![Named { name: Subject::Caller(who), count: 9 }];
    ReportArgs { subject: Subject::Verb(Name::new("notes.note.put")), kind: crossing::CALLS, tally: 50_000_000, machine: None, names }
}

/// The Owner cancels an ask of the pack's in `tasks` (`tasks.cancel.force`): it reads withdrawn, with no settlement.
fn the_owner_cancels(vault: &mut Vault, ask: Id) {
    let _: pack_tasks::forms::Moved = vault.owner(pack_tasks::verbs::CANCEL_FORCE, &pack_tasks::forms::NoteArgs { task: ask, text: String::new(), attempt: None }, place());
}

/// The fourth reading's MED 1 (a): the Owner cancels the ask in the real `tasks`; a caller not named before then
/// marks it owed a withdrawal. The next sweep's withdrawal is refused with the real `tasks`' word for an ask that no
/// longer stands: the question is freed and asked anew in that sweep, and over three sweeps the pack's receipts show
/// ONE withdrawal (refused with that word) and ONE new ask: no refused withdrawal again.
#[test]
fn an_ask_the_owner_cancelled_frees_its_owed_question_at_the_next_sweep_and_no_withdrawal_is_tried_again() {
    let (mut vault, owner, ids, of, first) = a_verbs_question_asked(&["first", "second"]);
    the_owner_cancels(&mut vault, first);
    let _: Reported = vault.owner(verbs::REPORT, &a_verbs_report(ids[1]), place());
    assert_eq!(the_question(&mut vault, &of).state, QuestionState::Withdrawing { ask: first });
    let _ = vault.tick_after(15_000);
    let QuestionState::Asked { ask: Some(_) } = the_question(&mut vault, &of).state else { panic!("freed at the next sweep") };
    for _ in 0..2 {
        let _ = vault.tick_after(15_000);
    }
    let freed = the_question(&mut vault, &of);
    let QuestionState::Asked { ask: Some(second) } = freed.state else { panic!("freed and asked anew: {:?}", freed.state) };
    assert_eq!((freed.asks, asks_open_with(&mut vault, owner)), (2, vec![second]), "one ask stands");
    let receipts: Vec<core_gate::types::Receipt> =
        vault.stored_rows().into_iter().filter(|(key, _)| key.table == core_gate::kinds::TABLE_RECEIPT).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    let words = |verb: &Name| receipts.iter().filter(|r| &r.verb == verb).map(|r| r.word.clone()).collect::<Vec<_>>();
    assert_eq!(words(&outside::TASKS_ASK_WITHDRAW), vec![Some(pack_tasks::words::NOT_IN_THAT_STATE)], "ONE withdrawal, refused: the ask no longer stands");
    assert_eq!(words(&outside::TASKS_ASK).len(), 2, "the first ask, and ONE new ask in three sweeps");
}

/// The fourth reading's MED 1 (c): an asked question whose ask the Owner cancelled gets no settlement. Within
/// `volume.answer.covers_seconds` of the ask the sweep waits; past it, the sweep reads the ask with `tasks.get`, finds
/// it withdrawn and opens the question as after a settlement with no answer; it is asked once more, then left.
#[test]
fn an_asked_question_whose_ask_the_owner_cancelled_opens_past_the_covers_seconds_and_is_asked_once_more() {
    let (mut vault, owner, _, of, first) = a_verbs_question_asked(&["first"]);
    assert!(is_done(&vault.set(None, keys::ANSWER_COVERS_SECONDS, Value::Int(40))));
    the_owner_cancels(&mut vault, first);
    sweep_and_confirm(&mut vault);
    assert_eq!(the_question(&mut vault, &of).state, QuestionState::Asked { ask: Some(first) }, "within the covers seconds it waits");
    for _ in 0..4 {
        sweep_and_confirm(&mut vault);
    }
    let again = the_question(&mut vault, &of);
    let QuestionState::Asked { ask: Some(second) } = again.state else { panic!("opened and asked once more: {:?}", again.state) };
    assert_ne!(second, first);
    assert_eq!((again.asks, asks_open_with(&mut vault, owner)), (2, vec![second]), "one ask stands");
}

/// SETTLED-BEFORE-WITHDRAWN: the Owner answers the ask; before a sweep reads the settlement, a caller not named
/// before marks the ask owed a withdrawal. The withdrawal is refused (the ask settled): the Owner's answer is kept as
/// the earlier one, with the Owner as its source, and the new caller's check is asked as a new round (`asks` 1).
#[test]
fn an_answer_given_before_the_ask_is_withdrawn_is_kept_as_the_earlier_answer_and_the_new_check_is_asked() {
    let (mut vault, owner, ids, of, first) = a_verbs_question_asked(&["first", "second"]);
    let answer = pack_tasks::forms::AnswerArgs { ask: first, option: Verdict::ABot.option().to_string(), evidence: Vec::new(), text: None };
    let _: pack_tasks::forms::Answered = vault.owner(pack_tasks::verbs::ANSWER, &answer, place());
    let _: Reported = vault.owner(verbs::REPORT, &a_verbs_report(ids[1]), place());
    assert_eq!(the_question(&mut vault, &of).state, QuestionState::Withdrawing { ask: first });
    sweep_and_confirm(&mut vault);
    let after = the_question(&mut vault, &of);
    let earlier = after.earlier.clone().expect("the Owner's answer is kept");
    assert_eq!((earlier.verdict, earlier.by), (Verdict::ABot, pack_call_volume::forms::AnsweredBy::Person(owner)));
    let QuestionState::Asked { ask: Some(second) } = after.state else { panic!("the new check is asked: {:?}", after.state) };
    assert_eq!((after.asks, asks_open_with(&mut vault, owner)), (1, vec![second]));
}

/// The fourth reading's MED 2 (old `evidence.rs` `superseded`, FIX 10868 with FIX 9531: the new caller gets a new
/// check that IS asked): the Owner answers a verb's question after its second ask; a caller not named before then
/// reopens it. The Owner's answer is kept as the earlier one, a new round of asks begins, and ONE new ask goes out.
#[test]
fn an_answered_question_a_new_caller_reopens_after_two_asks_is_put_to_the_owner_once_more() {
    let (mut vault, owner, ids, of, _) = a_verbs_question_asked(&["first", "second", "third"]);
    let _: Reported = vault.owner(verbs::REPORT, &a_verbs_report(ids[1]), place());
    sweep_and_confirm(&mut vault);
    let asked = the_question(&mut vault, &of);
    let QuestionState::Asked { ask: Some(second) } = asked.state else { panic!("asked twice") };
    assert_eq!(asked.asks, 2);
    let answer = pack_tasks::forms::AnswerArgs { ask: second, option: Verdict::ValidBurst.option().to_string(), evidence: Vec::new(), text: None };
    let _: pack_tasks::forms::Answered = vault.owner(pack_tasks::verbs::ANSWER, &answer, place());
    sweep_and_confirm(&mut vault);
    assert!(matches!(the_question(&mut vault, &of).state, QuestionState::Answered { .. }), "the Owner answered");
    let _: Reported = vault.owner(verbs::REPORT, &a_verbs_report(ids[2]), place());
    sweep_and_confirm(&mut vault);
    sweep_and_confirm(&mut vault);
    let anew = the_question(&mut vault, &of);
    let QuestionState::Asked { ask: Some(third) } = anew.state else { panic!("the new caller's check is asked: {:?}", anew.state) };
    assert_eq!((anew.asks, asks_open_with(&mut vault, owner)), (1, vec![third]), "ONE new ask stands");
    assert!(anew.earlier.is_some_and(|e| e.verdict == Verdict::ValidBurst), "the Owner's answer is the earlier one");
}
