//! The commitments pack in a real, rooted vault through the base host and the Gate: install, call and tick only.
//! Each sentence of the pack's gate (its brief, section 6) is one test, named as the sentence; each old rule the
//! port carries is one test, named as the rule. Sentence 9 is asked at the end of every sentence's test.

mod hearer_example;
mod tasks_example;

use core_gate::core_body::part_a::memory::{self as memory_verbs, PutRecordInput};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, Source, record_key};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::ActInput;
use pack_commitments::forms::{
    Birth, BirthKind, Content, DueRef, DueRow, KeepArgs, Ledger, LedgerArgs, LinkArgs, MakeArgs, Made, Moved, OccurrenceSeen, Occurrences, Party, PartyKind, Phase, Promise, PromiseRef, PromiseSeen, QuotaWindow, ReleaseArgs, ReplaceArgs, Replaced,
    Schedule, Settled, Stated, Strength,
};
use pack_commitments::{FIELD_RELEASES, declaration, jobs, keys, kinds, receipts, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use std::collections::{BTreeMap, BTreeSet};
use tasks_example::{TaskRef, TaskSeen};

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

fn someone() -> Id {
    Id::of(TEST, &[b"the counterpart"])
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

fn promise(text: &str, counterpart: Id, schedule: Schedule) -> Promise {
    Promise {
        obligor: Party { kind: PartyKind::Owner, entity: Id::of(TEST, &[b"the debtor"]) },
        counterpart,
        content: Content { text: text.to_string(), payload_ref: None },
        schedule: Some(schedule),
        strength: Strength::Commitment,
        stated: Stated::Open,
        birth: Birth { kind: BirthKind::SurfaceAction, reference: "surface/action/1".into() },
        lead_seconds: None,
    }
}

/// A promise the draft of a signing document names: made not yet open.
fn draft(text: &str, counterpart: Id, schedule: Schedule) -> Promise {
    Promise { stated: Stated::NotYetOpen, birth: Birth { kind: BirthKind::EsignDocument, reference: "esign/document/1".into() }, ..promise(text, counterpart, schedule) }
}

/// The refusal an agent's call ends in: at once, or after a person's yes to the CALL (an agent's write through a
/// pack's verb is held for it; the yes does not make the agent a person).
fn agents_refusal(vault: &mut Vault, answer: CallAnswer) -> Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        _held => vault.confirm_every_open_ask().1.into_iter().next().expect("the agent's call is refused after the yes to it"),
    }
}

fn args(promise: Promise) -> MakeArgs {
    MakeArgs { promise, task: None, born_from: Vec::new(), extracted: false }
}

fn make(vault: &mut Vault, promise: Promise, born_from: Vec<RowKey>) -> Made {
    vault.owner(verbs::MAKE, &MakeArgs { born_from, ..args(promise) }, home())
}

fn due_in(vault: &Vault, ms: u64) -> Schedule {
    Schedule::Once { due: Moment(vault.now() + ms) }
}

/// A record the Owner puts with the core's own verb: a turn a promise is born from, a row that shows it kept, or
/// (with the field that names a promise) the Owner's word that releases it.
fn record(vault: &mut Vault, text: &str, fields: &[(&str, String)]) -> RowKey {
    let fields: BTreeMap<String, String> = fields.iter().map(|(name, value)| (name.to_string(), value.clone())).collect();
    let input = PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: text.into(), fields, source: Source::UserStated, level: level::PRIVATE, written_from: Vec::new(), origin: [b"test origin of: ".as_slice(), &Id::of(TEST, &[text.as_bytes()]).to_stored()].concat() };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&input).expect("plain data"), ..ActInput::default() };
    let (output, _) = done(vault.owner_frame(memory_verbs::PUT_RECORD, frame, home()), &memory_verbs::PUT_RECORD);
    decode(&output)
}

fn turn(vault: &mut Vault, text: &str) -> RowKey {
    record(vault, text, &[])
}

/// A task of the example `tasks`, owned by the Owner and held by `holder`.
fn a_task(vault: &mut Vault, name: &[u8], holder: Id) -> Id {
    vault.owner(tasks_example::ASSIGN, &tasks_example::AssignArgs { task: Id::of(TEST, &[name]), assignee: holder }, home())
}

/// The due rows as they are stored, after a close; the vault is opened again.
fn due_rows(vault: &mut Vault) -> Vec<DueRow> {
    let rows: Vec<DueRow> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::DUE).map(|(_, row)| DueRow::of_record(&row).expect("a due record reads")).collect();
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

fn state_of(vault: &mut Vault, id: Id) -> PromiseSeen {
    vault.owner(verbs::GET, &PromiseRef { promise: id }, home())
}

/// Ticks, allowing the one refusal of the core's hearing after an erase (`store.feed_gap`, need C-3) and no other.
fn ticks_allowing_the_cores_feed_gap(vault: &mut Vault) {
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "no other refusal: {refusals:?}");
}

/// Sentence 9, asked at the end of every sentence's test: of every stored row whose table is not the pack's, none
/// is a request that leaves the Store (an effect outside, a read outside), and the pack's declaration reaches no
/// loss, offers and fills no port and declares no outside request.
fn nothing_left_the_store(vault: &mut Vault) {
    let d = declaration();
    assert!(d.verbs.iter().all(|v| v.losses.is_empty() && v.ports.is_empty()) && d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.requests.shapes.is_empty());
    let leaving = [core_gate::kinds::TABLE_INTENT, core_gate::kinds::TABLE_READ_LEFT];
    let others: Vec<Name> = vault.stored_rows().into_iter().map(|(key, _)| key.table).filter(|table| !table.as_str().starts_with("commitments.")).collect();
    vault.reopen();
    assert!(others.contains(&core_gate::kinds::TABLE_RECEIPT), "the scan sees the rows of the other tables");
    let left: BTreeSet<&str> = others.iter().filter(|table| leaving.contains(table)).map(|table| table.as_str()).collect();
    assert!(left.is_empty(), "no row of a request that leaves the Store: {left:?}");
}

#[test]
fn a_promise_whose_due_time_passes_gets_coming_due_due_and_lapsed_each_once_and_its_claim_is_unchanged() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, someone(), schedule), Vec::new());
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
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Open, "a lapse is a row beside the promise, not a state of it");
    nothing_left_the_store(&mut vault);
}

#[test]
fn with_a_close_and_a_reopen_between_two_phases_the_late_phase_fires_once_at_the_next_tick_and_no_phase_fires_twice() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, someone(), schedule), Vec::new());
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
    nothing_left_the_store(&mut vault);
}

#[test]
fn a_promise_with_an_interval_one_occurrence_lapses_and_the_next_still_comes_due_and_a_second_run_of_project_for_the_same_window_makes_no_second_occurrence() {
    let mut vault = vault();
    let schedule = Schedule::Interval { period_ms: 2 * DAY, anchor: Moment(vault.now() + 2 * DAY) };
    let made = make(&mut vault, promise(WORDS, someone(), schedule), Vec::new());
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
    let stored = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::OCCURRENCE).count();
    vault.reopen();
    assert_eq!(stored, 2, "two occurrence rows are stored");
    nothing_left_the_store(&mut vault);
}

#[test]
fn keep_with_no_reference_is_refused_release_on_the_debtors_own_word_is_refused_and_after_a_keep_no_further_deadline_of_that_occurrence_fires() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, ben.person.into(), schedule), Vec::new());
    let occurrence = made.occurrence.expect("a first occurrence");
    let no_reference = refused(vault.owner_answer(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence, reference: None }, home()));
    assert_eq!(no_reference.word, words::NO_EVIDENCE);
    let itself = refused(vault.owner_answer(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence, reference: Some(record_key(RecordId(made.promise))) }, home()));
    assert_eq!(itself.word, words::NO_EVIDENCE, "the promise is no evidence of itself");
    // The Owner owes it. His own call with no word, a row he wrote, and a row he wrote that names the promise are
    // all the debtor's own word.
    let own_word = turn(&mut vault, "I release myself");
    let own_word_about_it = record(&mut vault, "I say it is released", &[(FIELD_RELEASES, made.promise.to_hex())]);
    for word in [None, Some(own_word), Some(own_word_about_it)] {
        let release = refused(vault.owner_answer(verbs::RELEASE, &ReleaseArgs { promise: made.promise, word }, home()));
        assert_eq!(release.word, words::NO_EVIDENCE);
    }
    let shown = turn(&mut vault, "the lease came back signed");
    let settled: Settled = vault.owner(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence, reference: Some(shown) }, home());
    assert!(settled.evidence.is_some(), "the keep wrote its evidence");
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(phases_of(&due_rows(&mut vault), occurrence).is_empty(), "no deadline of the kept occurrence fired");
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Kept);
    nothing_left_the_store(&mut vault);
}

/// The reading's heavy line: what a caller points at is data. A row of the counterpart's releases a promise only
/// when it is ABOUT THAT PROMISE; a row of theirs about anything else, their own promise to a third party among
/// them, releases nothing.
#[test]
fn a_release_that_points_at_a_row_of_the_counterparts_about_anything_else_releases_nothing_and_their_row_about_this_promise_does() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let owner: Id = vault.owner_person().into();
    // A third party owes the Owner. Ben, who is not the one it is owed to, asks for the release.
    let due = due_in(&vault, 2 * DAY);
    let owed_to_the_owner = |text: &str| Promise { obligor: Party { kind: PartyKind::ThirdParty, entity: Id::of(TEST, &[b"a tenant"]) }, ..promise(text, owner, due.clone()) };
    let made = make(&mut vault, owed_to_the_owner(WORDS), Vec::new());
    let other = make(&mut vault, owed_to_the_owner("another promise owed to the Owner"), Vec::new());
    let his_own = make(&mut vault, promise("what the Owner promised a third party", someone(), due.clone()), Vec::new());
    let unrelated = turn(&mut vault, "the Owner wrote about the weather");
    let about_the_other = record(&mut vault, "the other one can go", &[(FIELD_RELEASES, other.promise.to_hex())]);
    let about_this = record(&mut vault, "no need to send it", &[(FIELD_RELEASES, made.promise.to_hex())]);
    for word in [None, Some(unrelated), Some(about_the_other), Some(record_key(RecordId(his_own.promise)))] {
        let refusal = refused(vault.call_as(&ben.key, verbs::RELEASE, &ReleaseArgs { promise: made.promise, word: word.clone() }, home()));
        assert_eq!(refusal.word, words::NO_EVIDENCE, "{word:?} releases nothing");
    }
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Open);
    let settled: Settled = decode(&done(vault.call_as(&ben.key, verbs::RELEASE, &ReleaseArgs { promise: made.promise, word: Some(about_this) }, home()), &verbs::RELEASE).0);
    assert!(settled.evidence.is_some());
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Released);
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(due_rows(&mut vault).iter().all(|row| row.promise != made.promise), "no deadline of a released promise fires");
    nothing_left_the_store(&mut vault);
}

#[test]
fn the_one_a_promise_is_owed_to_releases_it_by_their_own_call_and_that_ends_its_deadlines() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, ben.person.into(), schedule), Vec::new());
    let (output, receipt) = done(vault.call_as(&ben.key, verbs::RELEASE, &ReleaseArgs { promise: made.promise, word: None }, home()), &verbs::RELEASE);
    assert!(decode::<Settled>(&output).evidence.is_some(), "his call wrote the evidence: the row he wrote about this promise");
    assert_eq!(receipt.word, Some(receipts::RELEASED));
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(due_rows(&mut vault).iter().all(|row| row.promise != made.promise), "no deadline of a released promise fires");
    nothing_left_the_store(&mut vault);
}

/// The old `Inert -> Released`: a promise a signing document's draft names is released when the document is
/// declined, voided or expires; nobody's word is asked for what was never in force. This is also how the one who
/// made a promise not yet open takes the make back.
#[test]
fn a_promise_not_yet_open_is_released_with_no_word_as_on_a_decline_a_void_or_an_expiry_of_its_signing_document() {
    let mut vault = vault();
    let inert = draft(WORDS, someone(), due_in(&vault, 2 * DAY));
    let made = make(&mut vault, inert, Vec::new());
    assert_eq!(made.occurrence, None);
    let settled: Settled = vault.owner(verbs::RELEASE, &ReleaseArgs { promise: made.promise, word: None }, home());
    assert!(settled.evidence.is_some());
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Released);
    let opened = refused(vault.owner_answer(verbs::OPEN, &PromiseRef { promise: made.promise }, home()));
    assert_eq!(opened.word, words::NOT_OPEN, "a released promise is not opened");
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(due_rows(&mut vault).is_empty(), "it never came due");
}

#[test]
fn a_reader_with_no_grant_at_the_promises_place_gets_neither_the_promise_nor_its_occurrences_from_get_or_ledger() {
    let mut vault = vault();
    let counterpart = someone();
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, counterpart, schedule), Vec::new());
    let ledger: Ledger = vault.owner(verbs::LEDGER, &LedgerArgs { counterpart }, home());
    assert_eq!(ledger.owed_to.len(), 1, "the Owner sees the line he is owed to them");
    let none = vault.let_in("Cy", None);
    assert!(matches!(vault.call_as(&none.key, verbs::GET, &PromiseRef { promise: made.promise }, home()), CallAnswer::Refused { .. }), "no Grant: no promise");
    assert!(matches!(vault.call_as(&none.key, verbs::LEDGER, &LedgerArgs { counterpart }, home()), CallAnswer::Refused { .. }));
    assert!(matches!(vault.call_as(&none.key, verbs::OCCURRENCES, &PromiseRef { promise: made.promise }, home()), CallAnswer::Refused { .. }), "nor its occurrences");
    vault.tick_after(DAY + 1_000);
    let due = record_key(RecordId(made.promise));
    let due = vault.stored_rows().into_iter().find(|(_, row)| row.kind == kinds::DUE).map_or(due, |(key, _)| key);
    vault.reopen();
    let due = DueRef { due: Id::from_stored(&due.key).expect("a due record's key is its id") };
    let _: DueRow = vault.owner(verbs::GET_DUE, &due, home());
    assert!(matches!(vault.call_as(&none.key, verbs::GET_DUE, &due, home()), CallAnswer::Refused { .. }), "nor a due record of it");
    let other = vault.let_in("Dee", Some(elsewhere()));
    assert!(matches!(vault.call_as(&other.key, verbs::GET, &PromiseRef { promise: made.promise }, home()), CallAnswer::Refused { .. }), "a member elsewhere is refused here");
    let there = refused(vault.call_as(&other.key, verbs::GET, &PromiseRef { promise: made.promise }, elsewhere()));
    assert_eq!(there.word, words::NO_SUCH_PROMISE, "and at her own place the promise is not there");
    let empty: Ledger = decode(&done(vault.call_as(&other.key, verbs::LEDGER, &LedgerArgs { counterpart }, elsewhere()), &verbs::LEDGER).0);
    assert!(empty.owed_to.is_empty() && empty.owed_by.is_empty(), "her ledger holds nothing of it");
    let occurrences = vault.call_as(&other.key, verbs::OCCURRENCES, &PromiseRef { promise: made.promise }, elsewhere());
    assert_eq!(refused(occurrences).word, words::NO_SUCH_PROMISE);
    assert_eq!(refused(vault.call_as(&other.key, verbs::GET_DUE, &due, elsewhere())).word, words::NO_SUCH_PROMISE, "the due record is not there for her");
    nothing_left_the_store(&mut vault);
}

#[test]
fn erasing_the_turn_a_promise_was_born_from_removes_the_promise_its_occurrences_its_due_rows_and_its_evidence_and_no_deadline_of_theirs_fires_afterwards() {
    let mut vault = vault();
    let born = turn(&mut vault, "in this turn I said I would send the lease");
    let schedule = Schedule::Interval { period_ms: 2 * DAY, anchor: Moment(vault.now() + 2 * DAY) };
    let made = make(&mut vault, promise(WORDS, someone(), schedule), vec![born.clone()]);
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
    let switch = |vault: &mut Vault, verb: Name| done(vault.owner_answer(verb.clone(), &pack_commitments::PACK, core_vault::log::log_place()), &verb);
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
    nothing_left_the_store(&mut vault);
}

#[test]
fn a_text_of_8193_bytes_is_refused_and_names_commitments_text_max_and_with_the_key_raised_the_same_text_lands() {
    let mut vault = vault();
    let long = "a".repeat(8_193);
    let schedule = due_in(&vault, 2 * DAY);
    let refusal = refused(vault.owner_answer(verbs::MAKE, &args(promise(&long, someone(), schedule.clone())), home()));
    assert_eq!(refusal.word, words::TEXT_TOO_LONG);
    assert!(refusal.to_string().contains(keys::TEXT_MAX.as_str()), "the refusal names the key: {refusal}");
    done(vault.set(None, keys::TEXT_MAX, Value::Int(8_193)), &core_gate::core_body::part_a::setting::SET);
    let made = make(&mut vault, promise(&long, someone(), schedule), Vec::new());
    assert!(made.occurrence.is_some(), "the same text lands");
    nothing_left_the_store(&mut vault);
}

/// Sentence 9, after ALL of the above in one vault: a keep, a release, a replace, a result of a task, an erase and
/// every deadline of theirs.
#[test]
fn after_all_of_the_above_the_vault_holds_no_row_that_leaves_the_store_the_pack_sent_nothing_and_woke_nobody() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let ben_id: Id = ben.person.into();
    let due = due_in(&vault, 2 * DAY);
    let kept = make(&mut vault, promise(WORDS, someone(), due.clone()), Vec::new());
    let shown = turn(&mut vault, "the lease came back signed");
    let _: Settled = vault.owner(verbs::KEEP, &KeepArgs { promise: kept.promise, occurrence: kept.occurrence.expect("its occurrence"), reference: Some(shown) }, home());
    let released = make(&mut vault, promise("owed to Ben", ben_id, due.clone()), Vec::new());
    done(vault.call_as(&ben.key, verbs::RELEASE, &ReleaseArgs { promise: released.promise, word: None }, home()), &verbs::RELEASE);
    let replaced = make(&mut vault, promise("to be replaced", someone(), due.clone()), Vec::new());
    let _: Replaced = vault.owner(verbs::REPLACE, &ReplaceArgs { promise: replaced.promise, with: promise("its replacement", someone(), due.clone()) }, home());
    let task = a_task(&mut vault, b"the task of sentence nine", ben_id);
    let _: Made = vault.owner(verbs::MAKE, &MakeArgs { task: Some(task), ..args(promise("worked for by a task", someone(), due.clone())) }, home());
    done(vault.call_as(&ben.key, tasks_example::FINISH, &TaskRef { task }, home()), &tasks_example::FINISH);
    let born = turn(&mut vault, "the turn a promise is born from");
    make(&mut vault, promise("born from a turn", someone(), due.clone()), vec![born.clone()]);
    make(&mut vault, promise("left to lapse", someone(), due), Vec::new());
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(!due_rows(&mut vault).is_empty(), "deadlines fired");
    vault.erase_confirmed(&born, home());
    ticks_allowing_the_cores_feed_gap(&mut vault);
    nothing_left_the_store(&mut vault);
    assert!(vault.open_asks().is_empty(), "nobody is asked anything: the pack woke nobody");
}

#[test]
fn a_result_of_a_task_that_a_promise_names_from_the_holder_whose_accept_counts_makes_the_open_occurrence_read_as_kept_and_a_result_from_another_holder_changes_nothing() {
    use tasks_example::{FAIL, FINISH, MEET, MeetArgs, NOT_HOLDER, Outcome, TaskState};
    assert_eq!((pack_commitments::tasks::RESULT, pack_commitments::tasks::GET), (tasks_example::RESULT, tasks_example::GET), "spelt as tasks publishes them");
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let cy = vault.let_in("Cy", Some(home()));
    let ben_id: Id = ben.person.into();
    let (task, other) = (a_task(&mut vault, b"task one", ben_id), a_task(&mut vault, b"task two", ben_id));
    let promise_for = |vault: &mut Vault, t: Id| -> Made {
        let schedule = due_in(vault, 2 * DAY);
        vault.owner(verbs::MAKE, &MakeArgs { task: Some(t), ..args(promise(WORDS, someone(), schedule)) }, home())
    };
    let kept = promise_for(&mut vault, task);
    let untouched = promise_for(&mut vault, other);
    let cy_id: Id = cy.person.into();
    let (met, forked) = (a_task(&mut vault, b"task three", ben_id), a_task(&mut vault, b"task four", ben_id));
    let (by_another, beside_a_fork) = (promise_for(&mut vault, met), promise_for(&mut vault, forked));
    // Ben, the holder, finishes the first task. Cy, who holds nothing, is let finish nothing; the second task's
    // result is its owner's failing of it: a result that is not from the holder whose accept counts.
    done(vault.call_as(&ben.key, FINISH, &TaskRef { task }, home()), &FINISH);
    assert_eq!(refused(vault.call_as(&cy.key, FINISH, &TaskRef { task: other }, home())).word, NOT_HOLDER);
    done(vault.owner_answer(FAIL, &TaskRef { task: other }, home()), &FAIL);
    // Two results met, as the real pack's fold holds them when a second machine's arrives: a DONE result by Cy,
    // who does not hold the third task; and the holder's own done result of the fourth beside a fork with Cy.
    done(vault.call_as(&cy.key, MEET, &MeetArgs { task: met, fork: false }, home()), &MEET);
    done(vault.call_as(&cy.key, MEET, &MeetArgs { task: forked, fork: true }, home()), &MEET);
    vault.tick_after(1_000);
    vault.ticks(8);
    let seen: TaskSeen = vault.owner(tasks_example::GET, &TaskRef { task }, home());
    assert_eq!((seen.state, seen.result.map(|r| (r.outcome, r.by))), (TaskState::Done, Some((Outcome::Done, ben_id))), "the task reads as done, by its holder");
    let first = occurrences(&mut vault, kept.promise);
    assert_eq!(first.iter().map(|o| o.kept).collect::<Vec<_>>(), vec![true], "the open occurrence reads as kept");
    assert_eq!(state_of(&mut vault, kept.promise).state, Stated::Kept, "as after a keep by hand: one mechanism");
    let second = occurrences(&mut vault, untouched.promise);
    assert_eq!(second.iter().map(|o| o.kept).collect::<Vec<_>>(), vec![false], "a failed result changes nothing");
    let seen: TaskSeen = vault.owner(tasks_example::GET, &TaskRef { task: met }, home());
    assert_eq!((seen.state, seen.fork, seen.result.map(|r| (r.outcome, r.by))), (TaskState::Done, None, Some((Outcome::Done, cy_id))), "done, by one who is not its holder");
    let seen: TaskSeen = vault.owner(tasks_example::GET, &TaskRef { task: forked }, home());
    assert_eq!((seen.state, seen.fork, seen.result.map(|r| (r.outcome, r.by))), (TaskState::Done, Some((ben_id, cy_id)), Some((Outcome::Done, ben_id))), "done by its holder, beside a fork");
    for (promise, why) in [(by_another.promise, "a DONE result from another holder changes nothing"), (beside_a_fork.promise, "nor does a done result while who holds the task is disputed")] {
        assert_eq!(occurrences(&mut vault, promise).iter().map(|o| o.kept).collect::<Vec<_>>(), vec![false], "{why}");
        assert_eq!(state_of(&mut vault, promise).state, Stated::Open, "{why}");
    }
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(due_rows(&mut vault).iter().all(|row| row.promise != kept.promise), "no deadline of the kept occurrence fires");
    nothing_left_the_store(&mut vault);
}

#[test]
fn a_replaced_promise_fires_no_deadline_and_its_replacement_comes_due_in_its_place() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    let old = make(&mut vault, promise(WORDS, someone(), schedule), Vec::new());
    let later = due_in(&vault, 2 * DAY + 3_600_000);
    let args = ReplaceArgs { promise: old.promise, with: promise("send it by courier instead", someone(), later) };
    let replaced: Replaced = vault.owner(verbs::REPLACE, &args, home());
    let seen = state_of(&mut vault, old.promise);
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
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, someone(), schedule), Vec::new());
    let owner: Id = vault.owner_person().into();
    let task = a_task(&mut vault, b"a task", owner);
    let linked: Moved = vault.owner(verbs::LINK, &LinkArgs { promise: made.promise, task: Some(task) }, home());
    assert_eq!(linked.task, Some(task));
    assert_eq!(state_of(&mut vault, made.promise).task, Some(task));
    let _: Moved = vault.owner(verbs::LINK, &LinkArgs { promise: made.promise, task: None }, home());
    assert_eq!(state_of(&mut vault, made.promise).task, None, "the link before is back");
}

/// The old link door (`commitment_lifecycle.rs`, "fulfillment source is not a task brief", "brief fulfillment link
/// requires an open commitment").
#[test]
fn link_refuses_a_source_that_is_no_stored_task_and_a_promise_that_is_not_open() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, someone(), schedule.clone()), Vec::new());
    let no_task = Id::of(TEST, &[b"no task has this id"]);
    assert_eq!(refused(vault.owner_answer(verbs::LINK, &LinkArgs { promise: made.promise, task: Some(no_task) }, home())).word, words::NOT_A_TASK);
    assert_eq!(refused(vault.owner_answer(verbs::MAKE, &MakeArgs { task: Some(no_task), ..args(promise(WORDS, someone(), schedule.clone())) }, home())).word, words::NOT_A_TASK, "nor is a promise made for one");
    let owner: Id = vault.owner_person().into();
    let task = a_task(&mut vault, b"a task", owner);
    let inert = make(&mut vault, draft("not yet in force", someone(), schedule), Vec::new());
    assert_eq!(refused(vault.owner_answer(verbs::LINK, &LinkArgs { promise: inert.promise, task: Some(task) }, home())).word, words::NOT_OPEN, "a promise not yet open");
    let _: Settled = vault.owner(verbs::RELEASE, &ReleaseArgs { promise: inert.promise, word: None }, home());
    assert_eq!(refused(vault.owner_answer(verbs::LINK, &LinkArgs { promise: inert.promise, task: Some(task) }, home())).word, words::NOT_OPEN, "a released promise");
    let shown = turn(&mut vault, "the lease came back signed");
    let _: Settled = vault.owner(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence: made.occurrence.expect("its occurrence"), reference: Some(shown) }, home());
    assert_eq!(refused(vault.owner_answer(verbs::LINK, &LinkArgs { promise: made.promise, task: Some(task) }, home())).word, words::NOT_OPEN, "a kept promise");
}

/// The old `next_quota_due`: the week that holds NOW; "skipped weeks are never back-filled".
#[test]
fn a_count_in_a_week_takes_the_week_of_now_and_back_fills_no_skipped_week() {
    let mut vault = vault();
    // The test's clock starts at the epoch, a Thursday: go past the first Monday, so that every week is a whole one.
    // (Ticks after quiet weeks meet the core's `store.feed_gap` for a pack that hears, need C-3: that word alone
    // is allowed, here and below.)
    vault.machine.later(10 * DAY);
    ticks_allowing_the_cores_feed_gap(&mut vault);
    let schedule = Schedule::Quota { count: 2, window: QuotaWindow::IsoWeek { tz: "UTC".into() } };
    let made = make(&mut vault, promise(WORDS, someone(), schedule), Vec::new());
    assert_eq!(occurrences(&mut vault, made.promise).len(), 2, "the two of this week");
    // Three weeks with no run of the job, then one.
    vault.machine.later(21 * DAY);
    ticks_allowing_the_cores_feed_gap(&mut vault);
    let seen = occurrences(&mut vault, made.promise);
    let weeks: BTreeSet<u64> = seen.iter().map(|o| o.from.0).collect();
    assert_eq!((seen.len(), weeks.len()), (4, 2), "the first week and the week of now, none between: {seen:?}");
    let days = vault.now() / DAY;
    assert_eq!(weeks.iter().next_back().copied(), Some((days - (days + 3) % 7) * DAY), "the later two are of the week that holds now");
}

/// FIX 22383 and FIX 23511 of the old `commitment_lifecycle.rs`: a promise withdrawn while open never lapses, and
/// the phases that outlived it are dropped quietly.
#[test]
fn a_promise_archived_while_open_never_lapses_and_its_phases_are_dropped() {
    let mut vault = vault();
    let schedule = Schedule::Interval { period_ms: 2 * DAY, anchor: Moment(vault.now() + 2 * DAY) };
    let made = make(&mut vault, promise(WORDS, someone(), schedule), Vec::new());
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&record_key(RecordId(made.promise))).expect("plain data"), ..ActInput::default() };
    done(vault.owner_frame(memory_verbs::ARCHIVE, frame, home()), &memory_verbs::ARCHIVE);
    // `tick_after` and `ticks` let no firing be refused: the pack's own job ends quietly.
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(due_rows(&mut vault).is_empty(), "no phase of an archived promise is committed");
    let made_since = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::OCCURRENCE).count();
    vault.reopen();
    assert_eq!(made_since, 1, "and its series makes no further occurrence");
}

/// The old rule (`commitment_lifecycle.rs`, the Dreamer's proposal): a witness's guess is a proposal and takes no
/// effect; here it is in force only after a person opens it.
#[test]
fn a_promise_found_by_extraction_is_a_proposal_and_takes_no_effect_until_a_person_accepts_it() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    let made: Made = vault.owner(verbs::MAKE, &MakeArgs { extracted: true, ..args(promise(WORDS, someone(), schedule)) }, home());
    assert_eq!(made.occurrence, None, "a proposal has no occurrence");
    let seen = state_of(&mut vault, made.promise);
    assert_eq!((seen.state, seen.proposal), (Stated::NotYetOpen, true));
    vault.tick_after(DAY + 1_000);
    vault.ticks(8);
    assert!(due_rows(&mut vault).is_empty(), "a proposal arms no deadline");
    let ledger: Ledger = vault.owner(verbs::LEDGER, &LedgerArgs { counterpart: someone() }, home());
    assert!(ledger.owed_to.is_empty(), "and is owed to nobody yet");
    let (output, receipt) = done(vault.owner_answer(verbs::OPEN, &PromiseRef { promise: made.promise }, home()), &verbs::OPEN);
    assert_eq!((decode::<Moved>(&output).state, receipt.word), (Stated::Open, Some(receipts::OPENED)), "the Owner, a person, accepts it");
    vault.ticks(8);
    let first = occurrences(&mut vault, made.promise);
    assert_eq!(first.iter().map(|o| o.phases.clone()).collect::<Vec<_>>(), vec![vec![Phase::ComingDue]], "now it comes due");
}

/// The old `CommitmentRecord::validate`: "agent-owed commitments must have commitment strength", "commitment
/// schedule payload must be present".
#[test]
fn an_agents_promise_of_another_strength_and_a_promise_with_no_schedule_are_refused_not_rewritten() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    let mut agents = promise(WORDS, someone(), schedule.clone());
    agents.obligor.kind = PartyKind::Agent;
    agents.strength = Strength::Intention;
    assert_eq!(refused(vault.owner_answer(verbs::MAKE, &args(agents.clone()), home())).word, words::INPUT_UNREADABLE);
    agents.strength = Strength::Commitment;
    assert!(make(&mut vault, agents, Vec::new()).occurrence.is_some(), "an agent's commitment lands");
    let none = Promise { schedule: None, ..promise(WORDS, someone(), schedule) };
    assert_eq!(refused(vault.owner_answer(verbs::MAKE, &args(none), home())).word, words::INPUT_UNREADABLE);
}

/// The old sweep's bound (`LifecycleDue.at < now`): at the due moment a promise is due, not yet lapsed.
#[test]
fn lapsed_is_committed_strictly_after_the_due_moment_and_not_at_it() {
    let mut vault = vault();
    let due = Moment(vault.now() + 2 * DAY);
    let made = make(&mut vault, promise(WORDS, someone(), Schedule::Once { due }), Vec::new());
    let occurrence = made.occurrence.expect("a first occurrence");
    vault.tick_after(due.0 - vault.now());
    assert_eq!(vault.now(), due.0, "the tick ran at the due moment");
    assert_eq!(phases_of(&due_rows(&mut vault), occurrence), vec![Phase::ComingDue, Phase::Due], "due, and not lapsed, at the moment");
    let report = vault.tick_after(1);
    assert_eq!(phases_of(&due_rows(&mut vault), occurrence), vec![Phase::ComingDue, Phase::Due, Phase::Lapsed], "lapsed one moment later");
    assert!(report.receipts.iter().any(|r| r.verb == jobs::PHASE && r.word == Some(receipts::LAPSED)), "the firing's receipt ends in the word: {:?}", report.receipts);
}

/// The old payload's `lead_seconds`: one promise's own lead, where it has one.
#[test]
fn the_lead_time_of_one_promise_is_carried_and_moves_its_coming_due() {
    let mut vault = vault();
    let due = Moment(vault.now() + 2 * DAY);
    let hour = Promise { lead_seconds: Some(3_600), ..promise(WORDS, someone(), Schedule::Once { due }) };
    let made = make(&mut vault, hour, Vec::new());
    let occurrence = made.occurrence.expect("a first occurrence");
    assert_eq!(state_of(&mut vault, made.promise).value.lead_seconds, Some(3_600), "the lead is a field of the promise");
    vault.tick_after(DAY + 1_000);
    vault.ticks(8);
    assert!(due_rows(&mut vault).is_empty(), "the vault's lead of a day does not apply to it");
    vault.tick_after(due.0 - vault.now() - 1_800_000);
    assert_eq!(phases_of(&due_rows(&mut vault), occurrence), vec![Phase::ComingDue], "coming due inside its own hour");
}

/// "Kept" is read from the evidence that stands: the erase of the row a keep rested on takes the evidence, and
/// leaves no kept occurrence and no kept promise behind.
#[test]
fn an_erase_of_the_row_the_evidence_rests_on_leaves_no_kept_occurrence_behind_and_its_due_and_lapsed_still_fire() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, someone(), schedule), Vec::new());
    let occurrence = made.occurrence.expect("a first occurrence");
    let shown = turn(&mut vault, "the lease came back signed");
    let (output, receipt) = done(vault.owner_answer(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence, reference: Some(shown.clone()) }, home()), &verbs::KEEP);
    let evidence = record_key(RecordId(decode::<Settled>(&output).evidence.expect("evidence was written")));
    assert_eq!(receipt.word, Some(receipts::KEPT));
    assert_eq!((state_of(&mut vault, made.promise).state, occurrences(&mut vault, made.promise)[0].kept), (Stated::Kept, true));
    vault.erase_confirmed(&shown, home());
    ticks_allowing_the_cores_feed_gap(&mut vault);
    let evidence_left = vault.stored_rows().into_iter().any(|(key, _)| key == evidence);
    vault.reopen();
    assert!(!evidence_left, "the evidence went with the row it rested on");
    assert_eq!((state_of(&mut vault, made.promise).state, occurrences(&mut vault, made.promise)[0].kept), (Stated::Open, false), "nothing reads as kept with no evidence in the vault");
    // The arming of its deadlines does not rest on the evidence: open again, it comes due and lapses.
    vault.tick_after(3 * DAY);
    ticks_allowing_the_cores_feed_gap(&mut vault);
    assert_eq!(phases_of(&due_rows(&mut vault), occurrence), vec![Phase::ComingDue, Phase::Due, Phase::Lapsed], "open again, it comes due and lapses");
}

#[test]
fn a_make_and_a_replace_say_their_word_on_the_receipt() {
    let mut vault = vault();
    let schedule = due_in(&vault, 2 * DAY);
    let (output, receipt) = done(vault.owner_answer(verbs::MAKE, &args(promise(WORDS, someone(), schedule.clone())), home()), &verbs::MAKE);
    assert_eq!(receipt.word, Some(receipts::MADE));
    let with = promise("send it by courier instead", someone(), schedule);
    let (_, receipt) = done(vault.owner_answer(verbs::REPLACE, &ReplaceArgs { promise: decode::<Made>(&output).promise, with }, home()), &verbs::REPLACE);
    assert_eq!(receipt.word, Some(receipts::REPLACED));
}

#[test]
fn the_ledger_gives_what_is_owed_to_and_by_one_counterpart_sorted_by_due_time() {
    let mut vault = vault();
    let counterpart = someone();
    let (late, soon) = (due_in(&vault, 5 * DAY), due_in(&vault, 2 * DAY));
    let a = make(&mut vault, promise("the later one", counterpart, late.clone()), Vec::new());
    let b = make(&mut vault, promise("the sooner one", counterpart, soon), Vec::new());
    let theirs = |kind: PartyKind| Promise { obligor: Party { kind, entity: counterpart }, ..promise("what they owe", Id::of(TEST, &[b"someone else"]), late.clone()) };
    let c = make(&mut vault, theirs(PartyKind::ThirdParty), Vec::new());
    // The old ledger's rules: what the Owner owes is ours even when its entity is the contact's; a promise not yet
    // open is on no side.
    make(&mut vault, theirs(PartyKind::Owner), Vec::new());
    make(&mut vault, draft("not yet in force", counterpart, late), Vec::new());
    let ledger: Ledger = vault.owner(verbs::LEDGER, &LedgerArgs { counterpart }, home());
    assert_eq!(ledger.owed_to.iter().map(|l| l.promise).collect::<Vec<_>>(), vec![b.promise, a.promise], "owed to them, the sooner first");
    assert_eq!(ledger.owed_by.iter().map(|l| l.promise).collect::<Vec<_>>(), vec![c.promise], "owed by them: a third party's alone");
    // A lapsed occurrence is open no more: the old ledger listed open ones only.
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    let ledger: Ledger = vault.owner(verbs::LEDGER, &LedgerArgs { counterpart }, home());
    assert_eq!(ledger.owed_to.iter().map(|l| l.promise).collect::<Vec<_>>(), vec![a.promise], "the lapsed one is listed no more");
}

/// The one row this pack exists to publish: whoever reminds hears `commitments.due`. An example pack that hears the
/// kind is told each phase's record once, and reads what it says through `commitments.get_due`.
#[test]
fn another_pack_that_hears_commitments_due_is_told_each_phase_row_once() {
    let build = Build::default().with_pack(tasks_example::declaration(), tasks_example::body()).with_pack(declaration(), pack_commitments::body()).with_pack(hearer_example::declaration(), hearer_example::body());
    let mut vault = Vault::open(build);
    for d in [tasks_example::declaration(), declaration(), hearer_example::declaration()] {
        vault.install(&d);
    }
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, someone(), schedule), Vec::new());
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert_eq!(phases_of(&due_rows(&mut vault), made.occurrence.expect("its occurrence")).len(), 3, "the three phase rows are stored");
    let told: Vec<Vec<u8>> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == hearer_example::TOLD).map(|(key, _)| key.key).collect();
    vault.reopen();
    let of = |kind: &Name| told.iter().filter(|key| key.starts_with(kind.as_str().as_bytes())).count();
    assert_eq!(of(&kinds::PROMISE), 1, "the example hears: it was told the promise's record, a row of Memory's");
    assert_eq!(of(&kinds::DUE), 3, "and it is told each due record");
    let prefix = kinds::DUE.as_str().len() + 1;
    let mut said: Vec<DueRow> = told.iter().filter(|key| key.starts_with(kinds::DUE.as_str().as_bytes())).map(|key| {
        let due = Id::from_stored(&key[prefix..]).expect("the heard key is the record's id");
        vault.owner(verbs::GET_DUE, &DueRef { due }, home())
    }).collect();
    said.sort_by_key(|due| due.phase);
    assert!(said.iter().all(|due| due.promise == made.promise && Some(due.occurrence) == made.occurrence), "each names the promise and its occurrence: {said:?}");
    assert_eq!(said.iter().map(|due| due.phase).collect::<Vec<_>>(), vec![Phase::ComingDue, Phase::Due, Phase::Lapsed]);
}

/// The writer's class: an agent's call opens no proposal (a person accepts it), and what an agent promises is
/// written as a model's output, not as a person's statement.
#[test]
fn an_agent_opens_no_proposal_and_an_agents_own_promise_lands_as_a_models_output() {
    let mut vault = vault();
    let scout = vault.let_in_agent("Scout", Some(home()));
    let schedule = due_in(&vault, 2 * DAY);
    let made: Made = vault.owner(verbs::MAKE, &MakeArgs { extracted: true, ..args(promise(WORDS, someone(), schedule.clone())) }, home());
    // An agent's write through a pack's verb waits for a person's yes to the CALL; the yes does not make the agent
    // the person who accepts the proposal.
    let refusal = match vault.call_as(&scout.key, verbs::OPEN, &PromiseRef { promise: made.promise }, home()) {
        CallAnswer::Refused { refusal, .. } => refusal,
        _held => vault.confirm_every_open_ask().1.into_iter().next().expect("the agent's open is refused after the yes to its call"),
    };
    assert_eq!(refusal.word, words::NOT_OPEN);
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::NotYetOpen, "the proposal is not in force");
    let mut agents = promise("the agent will file the lease", someone(), schedule);
    agents.obligor = Party { kind: PartyKind::Agent, entity: scout.person.into() };
    if !matches!(vault.call_as(&scout.key, verbs::MAKE, &args(agents), home()), CallAnswer::Done { .. }) {
        let (receipts, refused) = vault.confirm_every_open_ask();
        assert!(refused.is_empty(), "the agent's own promise lands: {refused:?}");
        assert!(receipts.iter().any(|r| r.verb == verbs::MAKE && r.word == Some(receipts::MADE)), "{receipts:?}");
    }
    let written_as: Vec<Source> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::PROMISE).filter_map(|(_, row)| row.read::<core_pack_api::rows::memory::RecordBody>()).map(|body| body.source).collect();
    vault.reopen();
    assert!(written_as.contains(&Source::Generated) && !written_as.contains(&Source::UserStated), "the proposal as observed, the agent's as generated: {written_as:?}");
}

/// THE ONE WHO OWES NEVER ENDS WHAT THEY OWE BY THEIR OWN ACTS, in any number of calls: the replace.
#[test]
fn the_one_who_owes_ends_no_open_promise_by_a_replace_nor_by_a_replace_and_then_a_release() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let ben_id: Id = ben.person.into();
    let owner: Id = vault.owner_person().into();
    let due = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, ben_id, due.clone()), Vec::new());
    let replace = |vault: &mut Vault, promise: Id, with: Promise| vault.owner_answer(verbs::REPLACE, &ReplaceArgs { promise, with }, home());
    // A replacement not yet open would end the deadlines and put nothing in force in their place.
    assert_eq!(refused(replace(&mut vault, made.promise, draft("a draft instead", ben_id, due.clone()))).word, words::NOT_OPEN);
    // A replacement owed to the debtor himself, owed by someone else, or weaker ends what Ben is owed.
    let to_himself = promise("owed to myself", owner, due.clone());
    let by_another = Promise { obligor: Party { kind: PartyKind::ThirdParty, entity: someone() }, ..promise("someone else owes it", ben_id, due.clone()) };
    let weaker = Promise { strength: Strength::Intention, ..promise("I may send it", ben_id, due.clone()) };
    for with in [to_himself.clone(), by_another, weaker] {
        assert_eq!(refused(replace(&mut vault, made.promise, with)).word, words::NO_EVIDENCE);
    }
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Open, "what Ben is owed stands");
    // The two calls: a replacement that keeps who owes, to whom and how strongly lands; the debtor's release of
    // IT is refused as a release of the first is.
    let replaced: Replaced = decode(&done(replace(&mut vault, made.promise, promise("send it by courier instead", ben_id, due)), &verbs::REPLACE).0);
    for promise in [made.promise, replaced.new] {
        let release = refused(vault.owner_answer(verbs::RELEASE, &ReleaseArgs { promise, word: None }, home()));
        assert!([words::NO_EVIDENCE, words::NOT_OPEN].contains(&release.word), "{release}");
    }
    assert_eq!(refused(vault.owner_answer(verbs::RELEASE, &ReleaseArgs { promise: replaced.new, word: None }, home())).word, words::NO_EVIDENCE);
    assert_eq!(state_of(&mut vault, replaced.new).state, Stated::Open, "it is still owed");
    // The one it is owed to ends it by a replacement of his own call.
    done(vault.call_as(&ben.key, verbs::REPLACE, &ReplaceArgs { promise: replaced.new, with: to_himself }, home()), &verbs::REPLACE);
    assert_eq!(state_of(&mut vault, replaced.new).state, Stated::Replaced);
    nothing_left_the_store(&mut vault);
}

/// The old `Inert -> Released`, its cases only: not "any caller, any birth".
#[test]
fn a_promise_is_made_not_yet_open_only_as_a_proposal_or_a_signing_draft_and_a_draft_is_released_only_by_its_maker_or_the_one_it_would_be_owed_to() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let cy = vault.let_in("Cy", Some(home()));
    let due = due_in(&vault, 2 * DAY);
    let plain = Promise { stated: Stated::NotYetOpen, ..promise(WORDS, someone(), due.clone()) };
    assert_eq!(refused(vault.owner_answer(verbs::MAKE, &args(plain), home())).word, words::INPUT_UNREADABLE, "neither a proposal nor a signing draft");
    let a_draft = make(&mut vault, draft(WORDS, ben.person.into(), due), Vec::new());
    let release = |promise: Id| ReleaseArgs { promise, word: None };
    // Cy neither made the draft nor would be owed it; Ben, who would be, declines.
    assert_eq!(refused(vault.call_as(&cy.key, verbs::RELEASE, &release(a_draft.promise), home())).word, words::NOT_OPEN);
    done(vault.call_as(&ben.key, verbs::RELEASE, &release(a_draft.promise), home()), &verbs::RELEASE);
    assert_eq!(state_of(&mut vault, a_draft.promise).state, Stated::Released);
}

/// A proposal is declined by a person, as only a person accepts one: an agent's call ends none.
#[test]
fn a_proposal_is_released_by_a_person_and_an_agents_release_of_it_is_refused() {
    let mut vault = vault();
    let scout = vault.let_in_agent("Scout", Some(home()));
    let due = due_in(&vault, 2 * DAY);
    let release = |promise: Id| ReleaseArgs { promise, word: None };
    let proposal: Made = vault.owner(verbs::MAKE, &MakeArgs { extracted: true, ..args(promise("a proposal", someone(), due)) }, home());
    let answer = vault.call_as(&scout.key, verbs::RELEASE, &release(proposal.promise), home());
    assert_eq!(agents_refusal(&mut vault, answer).word, words::NOT_OPEN);
    assert_eq!(state_of(&mut vault, proposal.promise).state, Stated::NotYetOpen);
    let _: Settled = vault.owner(verbs::RELEASE, &release(proposal.promise), home());
    assert_eq!(state_of(&mut vault, proposal.promise).state, Stated::Released);
}

/// Who states a promise is read from the act: the flag `extracted` of the input lifts nothing. And the old rule of
/// a witnessed fulfilment (`commitment_lifecycle.rs`: a proposal "cannot close the live obligation") for a keep.
#[test]
fn what_an_agent_states_another_owes_is_a_proposal_whatever_flag_it_carries_and_an_agents_keep_or_replace_closes_nothing() {
    let mut vault = vault();
    let scout = vault.let_in_agent("Scout", Some(home()));
    let due = due_in(&vault, 2 * DAY);
    // The agent says the Owner owes, the flag down.
    if !matches!(vault.call_as(&scout.key, verbs::MAKE, &args(promise("the Owner will pay the deposit", someone(), due.clone())), home()), CallAnswer::Done { .. }) {
        let refused = vault.confirm_every_open_ask().1;
        assert!(refused.is_empty(), "the agent's statement lands, as a proposal: {refused:?}");
    }
    let stated: Vec<Id> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::PROMISE).filter_map(|(key, _)| Id::from_stored(&key.key)).collect();
    vault.reopen();
    assert_eq!(stated.len(), 1);
    let seen = state_of(&mut vault, stated[0]);
    assert_eq!((seen.state, seen.proposal), (Stated::NotYetOpen, true), "a proposal: not in force");
    assert!(occurrences(&mut vault, stated[0]).is_empty(), "it has no occurrence");
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(due_rows(&mut vault).is_empty(), "and arms no deadline");
    // An open promise of the Owner's: the agent's keep with a row, and its replace, are a witness's guess.
    let later = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, someone(), later.clone()), Vec::new());
    let shown = turn(&mut vault, "the lease came back signed");
    let keep = KeepArgs { promise: made.promise, occurrence: made.occurrence.expect("its occurrence"), reference: Some(shown) };
    let answer = vault.call_as(&scout.key, verbs::KEEP, &keep, home());
    assert_eq!(agents_refusal(&mut vault, answer).word, words::NO_EVIDENCE);
    let answer = vault.call_as(&scout.key, verbs::REPLACE, &ReplaceArgs { promise: made.promise, with: promise("the Owner will send it next year", someone(), later) }, home());
    assert_eq!(agents_refusal(&mut vault, answer).word, words::NOT_OPEN);
    let seen = state_of(&mut vault, made.promise);
    assert_eq!((seen.state, occurrences(&mut vault, made.promise)[0].kept), (Stated::Open, false), "the live promise is not closed");
}

/// The keep's reference is judged by its KIND: a due record, an evidence and another promise are records in
/// Memory's table, and prove nothing about a promise kept.
#[test]
fn a_keep_that_names_a_due_record_an_evidence_or_another_promise_is_refused() {
    let mut vault = vault();
    let due = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, someone(), due.clone()), Vec::new());
    let other = make(&mut vault, promise("another promise", someone(), due), Vec::new());
    vault.tick_after(DAY + 1_000);
    let shown = turn(&mut vault, "the other one was done");
    let _: Settled = vault.owner(verbs::KEEP, &KeepArgs { promise: other.promise, occurrence: other.occurrence.expect("its occurrence"), reference: Some(shown) }, home());
    let own: Vec<(Name, RowKey)> = vault.stored_rows().into_iter().filter(|(_, row)| [kinds::PROMISE, kinds::DUE, kinds::EVIDENCE].contains(&row.kind)).map(|(key, row)| (row.kind, key)).collect();
    vault.reopen();
    let kinds_seen: BTreeSet<&str> = own.iter().map(|(kind, _)| kind.as_str()).collect();
    assert_eq!(kinds_seen.len(), 3, "a promise, a due record and an evidence are stored: {kinds_seen:?}");
    let occurrence = made.occurrence.expect("its occurrence");
    for (kind, key) in own {
        let refusal = refused(vault.owner_answer(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence, reference: Some(key) }, home()));
        assert_eq!(refusal.word, words::NO_EVIDENCE, "a row of the kind {kind}");
    }
    assert!(!occurrences(&mut vault, made.promise)[0].kept);
}

/// A heard result settles the occurrence that is OPEN when it is heard, never one that lapsed.
#[test]
fn a_tasks_result_keeps_the_occurrence_that_is_open_and_never_one_that_lapsed() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let task = a_task(&mut vault, b"a task", ben.person.into());
    let schedule = Schedule::Interval { period_ms: 2 * DAY, anchor: Moment(vault.now() + 2 * DAY) };
    let made: Made = vault.owner(verbs::MAKE, &MakeArgs { task: Some(task), ..args(promise(WORDS, someone(), schedule)) }, home());
    let first = made.occurrence.expect("a first occurrence");
    vault.tick_after(2 * DAY + 1_000);
    vault.tick_after(DAY);
    vault.ticks(8);
    done(vault.call_as(&ben.key, tasks_example::FINISH, &TaskRef { task }, home()), &tasks_example::FINISH);
    vault.tick_after(1_000);
    vault.ticks(8);
    let seen = occurrences(&mut vault, made.promise);
    let of = |lapsed: bool| seen.iter().filter(|o| o.phases.contains(&Phase::Lapsed) == lapsed).map(|o| (o.occurrence == first, o.kept)).collect::<Vec<_>>();
    assert_eq!(of(true), vec![(true, false)], "the first lapsed and stays lapsed: {seen:?}");
    assert_eq!(of(false), vec![(false, true)], "the one open at the result is kept: {seen:?}");
}
