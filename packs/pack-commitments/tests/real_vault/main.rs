//! The commitments pack in a real, rooted vault through the base host and the Gate: install, call and tick only.
//! Each sentence of the pack's gate (its brief, section 6) is one test, named as the sentence.

mod tasks_example;

use core_gate::core_body::part_a::memory::{self as memory_verbs, PutRecordInput};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, Source, record_key};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::ActInput;
use pack_commitments::forms::{
    Birth, BirthKind, Content, DueRow, KeepArgs, MakeArgs, Made, OccurrenceSeen, Occurrences, Party, PartyKind, Phase, Promise, PromiseRef, PromiseSeen, ReleaseArgs, Schedule, Settled, Stated, Strength,
};
use pack_commitments::{declaration, jobs, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use std::collections::BTreeMap;

const TEST: Purpose = Purpose::new("commitments.real_vault_test");
const DAY: u64 = 86_400_000;
/// The words of the promise most tests make: looked for in every stored row after an erase.
const WORDS: &str = "send the signed lease back to the landlord";

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

/// A rooted vault with the pack installed by the core's verb and one tick, beside the example pack that writes
/// rows of the published form of `tasks` (the kind it hears must be declared in the build).
fn vault() -> Vault {
    let build = Build::default().with_pack(tasks_example::declaration(), tasks_example::body()).with_pack(declaration(), pack_commitments::body());
    let mut vault = Vault::open(build);
    vault.install(&tasks_example::declaration());
    vault.install(&declaration());
    vault
}

fn promise(text: &str, counterpart: Id, schedule: Option<Schedule>) -> Promise {
    Promise {
        obligor: Party { kind: PartyKind::Owner, entity: Id::of(TEST, &[b"the debtor"]) },
        counterpart,
        content: Content { text: text.to_string(), payload_ref: None },
        schedule,
        strength: Strength::Commitment,
        stated: Stated::Open,
        birth: Birth { kind: BirthKind::SurfaceAction, reference: "surface/action/1".into() },
    }
}

fn make(vault: &mut Vault, promise: Promise, born_from: Vec<RowKey>) -> Made {
    vault.owner(verbs::MAKE, &MakeArgs { promise, task: None, born_from, extracted: false }, home())
}

fn due_in(vault: &Vault, ms: u64) -> Schedule {
    Schedule::Once { due: Moment(vault.now() + ms) }
}

/// A record the Owner puts with the core's own verb: a turn a promise is born from, or a row that shows it kept.
fn turn(vault: &mut Vault, text: &str) -> RowKey {
    let input = PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: text.into(), fields: BTreeMap::new(), source: Source::UserStated, level: level::PRIVATE, written_from: Vec::new(), origin: [b"test origin of: ".as_slice(), &Id::of(TEST, &[text.as_bytes()]).to_stored()].concat() };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&input).expect("plain data"), ..ActInput::default() };
    let (output, _) = done(vault.owner_frame(memory_verbs::PUT_RECORD, frame, home()), &memory_verbs::PUT_RECORD);
    decode(&output)
}

/// The due rows as they are stored, after a close; the vault is opened again.
fn due_rows(vault: &mut Vault) -> Vec<DueRow> {
    let rows: Vec<DueRow> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::DUE).map(|(_, row)| row.read_in_form::<DueRow>().expect("a due row reads")).collect();
    vault.reopen();
    rows
}

fn phases_of(rows: &[DueRow], occurrence: Id) -> Vec<Phase> {
    let mut phases: Vec<Phase> = rows.iter().filter(|row| row.occurrence == occurrence).map(|row| row.phase).collect();
    phases.sort();
    phases
}

/// The stored row of a promise, after a close; the vault is opened again.
fn stored_promise(vault: &mut Vault, id: Id) -> Option<Row> {
    let key = record_key(RecordId(id));
    let row = vault.stored_rows().into_iter().find(|(k, _)| *k == key).map(|(_, row)| row);
    vault.reopen();
    row
}

fn occurrences(vault: &mut Vault, id: Id) -> Vec<OccurrenceSeen> {
    let seen: Occurrences = vault.owner(verbs::OCCURRENCES, &PromiseRef { promise: id }, home());
    seen.occurrences
}

/// Ticks, allowing the one refusal of the core's hearing after an erase (`store.feed_gap`, need C-3) and no other.
fn ticks_allowing_the_cores_feed_gap(vault: &mut Vault) {
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "no other refusal: {refusals:?}");
}

#[test]
fn a_promise_whose_due_time_passes_gets_coming_due_due_and_lapsed_each_once_and_its_claim_is_unchanged() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, Id::of(TEST, &[b"the counterpart"]), Some(schedule)), Vec::new());
    let occurrence = made.occurrence.expect("an open commitment has its first occurrence");
    let before = stored_promise(&mut vault, made.promise).expect("the promise is stored");
    assert!(due_rows(&mut vault).is_empty(), "nothing is due at the make");
    vault.tick_after(DAY + 1_000);
    assert_eq!(phases_of(&due_rows(&mut vault), occurrence), vec![Phase::ComingDue], "coming due a day before");
    vault.tick_after(DAY);
    vault.ticks(8);
    let rows = due_rows(&mut vault);
    assert_eq!(phases_of(&rows, occurrence), vec![Phase::ComingDue, Phase::Due, Phase::Lapsed], "three rows, each once: {rows:?}");
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert_eq!(due_rows(&mut vault).len(), 3, "no phase is written twice");
    assert_eq!(stored_promise(&mut vault, made.promise), Some(before), "the promise's row is unchanged");
    let seen: PromiseSeen = vault.owner(verbs::GET, &PromiseRef { promise: made.promise }, home());
    assert_eq!(seen.state, Stated::Open, "a lapse is a row beside the promise, not a state of it");
}

#[test]
fn with_a_close_and_a_reopen_between_two_phases_the_late_phase_fires_once_at_the_next_tick_and_no_phase_fires_twice() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, Id::of(TEST, &[b"the counterpart"]), Some(schedule)), Vec::new());
    let occurrence = made.occurrence.expect("a first occurrence");
    vault.tick_after(DAY + 1_000);
    assert_eq!(phases_of(&due_rows(&mut vault), occurrence), vec![Phase::ComingDue]);
    vault.close();
    vault.reopen();
    let report = vault.tick_after(2 * DAY);
    let fired = report.receipts.iter().filter(|r| r.verb == jobs::PHASE && r.end == ReceiptEnd::Applied && r.actor.kind == HolderKind::Pack).count();
    assert_eq!(fired, 1, "the late phase job fires once at the next tick: {:?}", report.receipts);
    assert_eq!(phases_of(&due_rows(&mut vault), occurrence), vec![Phase::ComingDue, Phase::Due, Phase::Lapsed]);
    vault.reopen();
    vault.ticks(8);
    assert_eq!(due_rows(&mut vault).len(), 3, "no phase fires twice after a reopen");
}

#[test]
fn a_promise_with_an_interval_one_occurrence_lapses_and_the_next_still_comes_due_and_a_second_run_of_project_for_the_same_window_makes_no_second_occurrence() {
    let mut vault = vault();
    let schedule = Schedule::Interval { period_ms: 2 * DAY, anchor: Moment(vault.now() + 2 * DAY) };
    let made = make(&mut vault, promise(WORDS, Id::of(TEST, &[b"the counterpart"]), Some(schedule)), Vec::new());
    let first = made.occurrence.expect("a first occurrence");
    vault.tick_after(2 * DAY + 1_000);
    vault.tick_after(DAY);
    vault.ticks(8);
    let seen = occurrences(&mut vault, made.promise);
    assert_eq!(seen.len(), 2, "the next occurrence was made: {seen:?}");
    let next = seen.iter().find(|o| o.occurrence != first).expect("a second occurrence");
    assert_eq!(seen.iter().find(|o| o.occurrence == first).map(|o| o.phases.clone()), Some(vec![Phase::ComingDue, Phase::Due, Phase::Lapsed]), "the first lapsed");
    assert_eq!(next.phases, vec![Phase::ComingDue], "the next comes due");
    // A run by hand of the job for the same window makes nothing more.
    let again: u64 = vault.owner(jobs::PROJECT, &record_key(RecordId(made.promise)), home());
    assert_eq!(again, 0);
    assert_eq!(occurrences(&mut vault, made.promise).len(), 2, "no second occurrence for the same window");
}

#[test]
fn keep_with_no_reference_is_refused_release_on_the_debtors_own_word_is_refused_and_after_a_keep_no_further_deadline_of_that_occurrence_fires() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, ben.person.into(), Some(schedule)), Vec::new());
    let occurrence = made.occurrence.expect("a first occurrence");
    let no_reference = refused(vault.owner_answer(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence, reference: None }, home()));
    assert_eq!(no_reference.word, words::NO_EVIDENCE);
    let itself = refused(vault.owner_answer(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence, reference: Some(record_key(RecordId(made.promise))) }, home()));
    assert_eq!(itself.word, words::NO_EVIDENCE, "the promise is no evidence of itself");
    // The Owner owes it; a row the Owner wrote is the debtor's own word.
    let own_word = turn(&mut vault, "I release myself");
    let release = refused(vault.owner_answer(verbs::RELEASE, &ReleaseArgs { promise: made.promise, word: Some(own_word) }, home()));
    assert_eq!(release.word, words::NO_EVIDENCE);
    let shown = turn(&mut vault, "the lease came back signed");
    let settled: Settled = vault.owner(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence, reference: Some(shown) }, home());
    assert!(settled.evidence.is_some(), "the keep wrote its evidence");
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(phases_of(&due_rows(&mut vault), occurrence).is_empty(), "no deadline of the kept occurrence fired");
    let seen: PromiseSeen = vault.owner(verbs::GET, &PromiseRef { promise: made.promise }, home());
    assert_eq!(seen.state, Stated::Kept);
}

#[test]
fn a_release_on_the_word_of_the_one_it_is_owed_to_lands_and_ends_its_deadlines() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, ben.person.into(), Some(schedule)), Vec::new());
    // Ben's own row: a promise of his, written by his call.
    let his = promise("Ben says the lease can wait", Id::of(TEST, &[b"someone"]), None);
    let his: Made = decode(&done(vault.call_as(&ben.key, verbs::MAKE, &MakeArgs { promise: his, task: None, born_from: Vec::new(), extracted: false }, home()), &verbs::MAKE).0);
    let settled: Settled = vault.owner(verbs::RELEASE, &ReleaseArgs { promise: made.promise, word: Some(record_key(RecordId(his.promise))) }, home());
    assert!(settled.evidence.is_some());
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(due_rows(&mut vault).iter().all(|row| row.promise != made.promise), "no deadline of a released promise fires");
}

#[test]
fn a_reader_with_no_grant_at_the_promises_place_gets_neither_the_promise_nor_its_occurrences_from_get_or_ledger() {
    let mut vault = vault();
    let counterpart = Id::of(TEST, &[b"the counterpart"]);
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, counterpart, Some(schedule)), Vec::new());
    let ledger: pack_commitments::forms::Ledger = vault.owner(verbs::LEDGER, &pack_commitments::forms::LedgerArgs { counterpart }, home());
    assert_eq!(ledger.owed_to.len(), 1, "the Owner sees the line he is owed to them");
    let none = vault.let_in("Cy", None);
    assert!(matches!(vault.call_as(&none.key, verbs::GET, &PromiseRef { promise: made.promise }, home()), CallAnswer::Refused { .. }), "no Grant: no promise");
    assert!(matches!(vault.call_as(&none.key, verbs::LEDGER, &pack_commitments::forms::LedgerArgs { counterpart }, home()), CallAnswer::Refused { .. }));
    let other = vault.let_in("Dee", Some(elsewhere()));
    assert!(matches!(vault.call_as(&other.key, verbs::GET, &PromiseRef { promise: made.promise }, home()), CallAnswer::Refused { .. }), "a member elsewhere is refused here");
    let there = refused(vault.call_as(&other.key, verbs::GET, &PromiseRef { promise: made.promise }, elsewhere()));
    assert_eq!(there.word, words::NO_SUCH_PROMISE, "and at her own place the promise is not there");
    let empty: pack_commitments::forms::Ledger = decode(&done(vault.call_as(&other.key, verbs::LEDGER, &pack_commitments::forms::LedgerArgs { counterpart }, elsewhere()), &verbs::LEDGER).0);
    assert!(empty.owed_to.is_empty() && empty.owed_by.is_empty(), "her ledger holds nothing of it");
    let occurrences = vault.call_as(&other.key, verbs::OCCURRENCES, &PromiseRef { promise: made.promise }, elsewhere());
    assert_eq!(refused(occurrences).word, words::NO_SUCH_PROMISE);
}

#[test]
fn erasing_the_turn_a_promise_was_born_from_removes_the_promise_its_occurrences_its_due_rows_and_its_evidence_and_no_deadline_of_theirs_fires_afterwards() {
    let mut vault = vault();
    let born = turn(&mut vault, "in this turn I said I would send the lease");
    let schedule = Schedule::Interval { period_ms: 2 * DAY, anchor: Moment(vault.now() + 2 * DAY) };
    let made = make(&mut vault, promise(WORDS, Id::of(TEST, &[b"the counterpart"]), Some(schedule)), vec![born.clone()]);
    vault.tick_after(2 * DAY + 1_000);
    vault.ticks(8);
    let first = made.occurrence.expect("a first occurrence");
    let shown = turn(&mut vault, "a row that shows a later one kept");
    let open = occurrences(&mut vault, made.promise).into_iter().find(|o| !o.kept).expect("an occurrence to keep");
    let settled: Settled = vault.owner(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence: open.occurrence, reference: Some(shown) }, home());
    let evidence = record_key(RecordId(settled.evidence.expect("evidence was written")));
    assert!(!phases_of(&due_rows(&mut vault), first).is_empty(), "due rows stand before the erase");
    assert!(!vault.tables_holding(WORDS.as_bytes()).is_empty(), "the promise's words are stored before the erase");
    vault.reopen();
    // The erase reaches everything with the pack's body switched off; switched on again, no deadline of it fires.
    let switch = |vault: &mut Vault, verb: core_pack_api::base::register::Name| done(vault.owner_answer(verb.clone(), &pack_commitments::PACK, core_vault::log::log_place()), &verb);
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase_confirmed(&born, home());
    ticks_allowing_the_cores_feed_gap(&mut vault);
    switch(&mut vault, core_pack::verbs::SWITCH_ON);
    // An erase after a close and an open leaves the core's hearing of a pack that was told nothing one refusal
    // `store.feed_gap` (the core's, filed as C-3); the test allows that word alone, as `proofs-host` ph-3 does.
    ticks_allowing_the_cores_feed_gap(&mut vault);
    vault.tick_after(10 * DAY);
    ticks_allowing_the_cores_feed_gap(&mut vault);
    assert!(due_rows(&mut vault).is_empty(), "no deadline of theirs fired afterwards");
    let left: Vec<String> = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("commitments.")).map(|(key, _)| key.table.as_str().to_string()).collect();
    vault.reopen();
    assert!(left.is_empty(), "no row of the pack's own tables stays: {left:?}");
    let promise_row = stored_promise(&mut vault, made.promise);
    assert!(promise_row.is_none(), "the promise's record is gone");
    assert!(vault.tables_holding(WORDS.as_bytes()).is_empty(), "no stored row holds the promise's words");
    vault.reopen();
    let evidence_left = vault.stored_rows().into_iter().any(|(key, _)| key == evidence);
    vault.reopen();
    assert!(!evidence_left, "the evidence is gone");
}

#[test]
fn a_text_of_8193_bytes_is_refused_and_names_commitments_text_max_and_with_the_key_raised_the_same_text_lands() {
    let mut vault = vault();
    let long = "a".repeat(8_193);
    let refusal = refused(vault.owner_answer(verbs::MAKE, &MakeArgs { promise: promise(&long, Id::of(TEST, &[b"c"]), None), task: None, born_from: Vec::new(), extracted: false }, home()));
    assert_eq!(refusal.word, words::TEXT_TOO_LONG);
    assert!(refusal.to_string().contains(keys::TEXT_MAX.as_str()), "the refusal names the key: {refusal}");
    done(vault.set(None, keys::TEXT_MAX, Value::Int(8_193)), &core_gate::core_body::part_a::setting::SET);
    let made = make(&mut vault, promise(&long, Id::of(TEST, &[b"c"]), None), Vec::new());
    assert!(made.occurrence.is_some(), "the same text lands");
}

#[test]
fn after_all_of_the_above_the_vault_holds_no_row_that_leaves_the_store_the_pack_sent_nothing_and_woke_nobody() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    make(&mut vault, promise(WORDS, Id::of(TEST, &[b"the counterpart"]), Some(schedule)), Vec::new());
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    // The declaration reaches none of the four losses, offers and fills no port and declares no outside request.
    let d = declaration();
    assert!(d.verbs.iter().all(|v| v.losses.is_empty() && v.ports.is_empty()) && d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.requests.shapes.is_empty());
    let outward: Vec<String> = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("gate.intent") || key.table.as_str().starts_with("gate.outside")).map(|(key, _)| key.table.as_str().to_string()).collect();
    assert!(outward.is_empty(), "no row of a request that leaves: {outward:?}");
}

#[test]
fn a_result_of_a_task_that_a_promise_names_from_the_holder_whose_accept_counts_makes_the_open_occurrence_read_as_kept_and_a_result_from_another_holder_changes_nothing() {
    use tasks_example::{ASSIGN, AssignArgs, FINISH, TaskRef};
    assert_eq!((pack_commitments::tasks::RESULT, pack_commitments::tasks::GET), (tasks_example::RESULT, tasks_example::GET), "spelt as tasks publishes them");
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let cy = vault.let_in("Cy", Some(home()));
    let (task, other) = (Id::of(TEST, &[b"task one"]), Id::of(TEST, &[b"task two"]));
    for t in [task, other] {
        let _: Id = vault.owner(ASSIGN, &AssignArgs { task: t, assignee: ben.person.into() }, home());
    }
    let promise_for = |vault: &mut Vault, t: Id| -> Made {
        let schedule = due_in(vault, 2 * DAY);
        vault.owner(verbs::MAKE, &MakeArgs { promise: promise(WORDS, Id::of(TEST, &[b"the counterpart"]), Some(schedule)), task: Some(t), born_from: Vec::new(), extracted: false }, home())
    };
    let kept = promise_for(&mut vault, task);
    let untouched = promise_for(&mut vault, other);
    // Ben, assigned, finishes the first task; Cy, who is not, writes a result of the second.
    done(vault.call_as(&ben.key, FINISH, &TaskRef { task }, home()), &FINISH);
    done(vault.call_as(&cy.key, FINISH, &TaskRef { task: other }, home()), &FINISH);
    vault.tick_after(1_000);
    vault.ticks(8);
    let seen: tasks_example::TaskSeenHead = vault.owner(tasks_example::GET, &TaskRef { task }, home());
    let ben_id: Id = ben.person.into();
    assert_eq!((seen.state, seen.assignee), (5, Some(ben_id)), "the task reads as done, by its assignee");
    let first = occurrences(&mut vault, kept.promise);
    assert_eq!(first.iter().map(|o| o.kept).collect::<Vec<_>>(), vec![true], "the open occurrence reads as kept");
    let second = occurrences(&mut vault, untouched.promise);
    assert_eq!(second.iter().map(|o| o.kept).collect::<Vec<_>>(), vec![false], "a result from another holder changes nothing");
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(due_rows(&mut vault).iter().all(|row| row.promise != kept.promise), "no deadline of the kept occurrence fires");
}

#[test]
fn a_replaced_promise_fires_no_deadline_and_its_replacement_comes_due_in_its_place() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    let old = make(&mut vault, promise(WORDS, Id::of(TEST, &[b"the counterpart"]), Some(schedule)), Vec::new());
    let later = due_in(&vault, 2 * DAY + 3_600_000);
    let args = pack_commitments::forms::ReplaceArgs { promise: old.promise, with: promise("send it by courier instead", Id::of(TEST, &[b"the counterpart"]), Some(later)) };
    let replaced: pack_commitments::forms::Replaced = vault.owner(verbs::REPLACE, &args, home());
    let seen: PromiseSeen = vault.owner(verbs::GET, &PromiseRef { promise: old.promise }, home());
    assert_eq!((seen.state, seen.replaced_by), (Stated::Replaced, Some(replaced.new)));
    vault.tick_after(4 * DAY);
    vault.ticks(8);
    let rows = due_rows(&mut vault);
    assert!(rows.iter().all(|row| row.promise != old.promise), "the old promise's deadlines were disarmed: {rows:?}");
    assert_eq!(phases_of(&rows, replaced.occurrence.expect("its first occurrence")), vec![Phase::ComingDue, Phase::Due, Phase::Lapsed]);
    let again = refused(vault.owner_answer(verbs::REPLACE, &args, home()));
    assert_eq!(again.word, words::NOT_OPEN, "a replaced promise is not replaced again");
}

#[test]
fn a_link_names_the_task_and_a_link_to_the_task_before_undoes_it() {
    let mut vault = vault();
    let made = make(&mut vault, promise(WORDS, Id::of(TEST, &[b"the counterpart"]), None), Vec::new());
    let task = Id::of(TEST, &[b"a task"]);
    let linked: pack_commitments::forms::Moved = vault.owner(verbs::LINK, &pack_commitments::forms::LinkArgs { promise: made.promise, task: Some(task) }, home());
    assert_eq!(linked.task, Some(task));
    let seen: PromiseSeen = vault.owner(verbs::GET, &PromiseRef { promise: made.promise }, home());
    assert_eq!(seen.task, Some(task));
    let _: pack_commitments::forms::Moved = vault.owner(verbs::LINK, &pack_commitments::forms::LinkArgs { promise: made.promise, task: None }, home());
    let seen: PromiseSeen = vault.owner(verbs::GET, &PromiseRef { promise: made.promise }, home());
    assert_eq!(seen.task, None, "the link before is back");
}

#[test]
fn the_ledger_gives_what_is_owed_to_and_by_one_counterpart_sorted_by_due_time() {
    let mut vault = vault();
    let counterpart = Id::of(TEST, &[b"the counterpart"]);
    let (late, soon) = (due_in(&vault, 5 * DAY), due_in(&vault, 2 * DAY));
    let a = make(&mut vault, promise("the later one", counterpart, Some(late)), Vec::new());
    let b = make(&mut vault, promise("the sooner one", counterpart, Some(soon)), Vec::new());
    let mut owed_by = promise("what they owe", Id::of(TEST, &[b"someone else"]), None);
    owed_by.obligor.entity = counterpart;
    let c = make(&mut vault, owed_by, Vec::new());
    let ledger: pack_commitments::forms::Ledger = vault.owner(verbs::LEDGER, &pack_commitments::forms::LedgerArgs { counterpart }, home());
    assert_eq!(ledger.owed_to.iter().map(|l| l.promise).collect::<Vec<_>>(), vec![b.promise, a.promise], "owed to them, the sooner first");
    assert_eq!(ledger.owed_by.iter().map(|l| l.promise).collect::<Vec<_>>(), vec![c.promise], "owed by them");
}
