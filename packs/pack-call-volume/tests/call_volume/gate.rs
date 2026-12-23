use core_gate::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::grant::roles::ADMIN;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_call_volume::forms::{
    LabelArgs, Moved, Named, QuestionRef, QuestionRow, QuestionSeen, QuestionState, QuestionsArgs, QuestionsSeen, ReportArgs,
    Reported, Subject, SweepPlace, Verdict,
};
use pack_call_volume::{body, crossing, declaration, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, refused};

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

/// The stored rows of the pack's table of questions, each read in its form by name, after a close (the vault is
/// reopened).
fn stored_questions(vault: &mut Vault) -> Vec<QuestionRow> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(k, r)| k.table == kinds::TABLE_QUESTION && !r.body.is_empty()).map(|(_, r)| r.read_in_form::<QuestionRow>().expect("a question reads")).collect()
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

/// The Owner answers the ask in words of their own, as the one who steers the table: neither of the two answers. The
/// next sweep reads that settlement: the question is open again with no verdict, its count of asks kept, and no ask
/// of `tasks` stands.
#[test]
fn an_ask_answered_in_own_words_is_no_verdict_and_leaves_its_question_open() {
    let (mut vault, owner, _, of, ask) = a_verbs_question_asked(&["first"]);
    let text = "Ask the team that runs the import first.".to_string();
    let in_own_words = pack_tasks::forms::SteerArgs::Answer { ask, text };
    let steered: pack_tasks::forms::Steered =
        vault.owner(pack_tasks::verbs::STEER, &in_own_words, place());
    assert_eq!(steered.state, pack_tasks::forms::TaskState::Settled);
    assert_eq!(the_question(&mut vault, &of).state, QuestionState::Asked { ask: Some(ask) });
    sweep_and_confirm(&mut vault);
    let after = the_question(&mut vault, &of);
    assert_eq!((after.state, after.asks), (QuestionState::Open, 1));
    assert!(after.earlier.is_none() && after.label.is_none(), "no verdict is kept");
    assert_eq!(asks_open_with(&mut vault, owner), Vec::<Id>::new());
}
