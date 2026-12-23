//! The commitments pack in a real, rooted vault through the base host and the Gate: install, call and tick only.
//! Each sentence of the pack's gate (its brief, section 6) is one test, named as the sentence; each old rule the
//! port carries is one test, named as the rule. Sentence 9 is asked at the end of every sentence's test.

mod hearer_example;
mod who_ends_a_promise;
mod whose_result_keeps;

use core_gate::core_body::part_a::memory::{self as memory_verbs, PutRecordInput};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{RecordId, Source, record_key};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{RowKey};
use core_pack_api::ActInput;
use pack_commitments::forms::{
    Birth, BirthKind, Content, DueRef, DueRow, Ledger, LedgerArgs, MakeArgs, Made, OccurrenceSeen, Occurrences, Party, PartyKind, Phase, Promise, PromiseRef, PromiseSeen, ReleaseArgs,
    Schedule, Settled, Stated, Strength,
};
use pack_commitments::{FIELD_RELEASES, declaration, jobs, kinds, verbs, words};
use pack_tasks::forms::{CreateArgs, Created, FinishArgs, Moved as TaskMoved, TaskRef};
use pack_tasks::verbs as task_verbs;
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use std::collections::{BTreeMap, BTreeSet};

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

/// A rooted vault with the pack installed by the core's verb, beside the real pack `tasks` whose results it hears.
fn vault() -> Vault {
    let build = Build::default().with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(declaration(), pack_commitments::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_tasks::declaration());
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
    let input = PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields,
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: [
            b"test origin of: ".as_slice(),
            &Id::of(TEST, &[text.as_bytes()]).to_stored(),
        ]
        .concat(),
        occurred: None,
    };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&input).expect("plain data"), ..ActInput::default() };
    let (output, _) = done(vault.owner_frame(memory_verbs::PUT_RECORD, frame, home()), &memory_verbs::PUT_RECORD);
    decode(&output)
}

fn turn(vault: &mut Vault, text: &str) -> RowKey {
    record(vault, text, &[])
}

/// A task of the real pack `tasks`, made by the Owner at home and assigned to `to`; nobody has taken a try of it.
fn assigned(vault: &mut Vault, line: &str, to: Id) -> Id {
    let created: Created = vault.owner(task_verbs::CREATE, &CreateArgs { assignee: Some(to), ..CreateArgs::line(line) }, home());
    created.task
}

/// A task assigned to `holder` (`None`: the Owner) and accepted by them: they hold its try, and their result is the
/// one whose accept counts.
fn a_task(vault: &mut Vault, line: &str, holder: Option<&LetIn>) -> Id {
    let to = holder.map_or_else(|| vault.owner_person().into(), |holder| holder.person.into());
    let task = assigned(vault, line, to);
    let _: TaskMoved = vault.done_by(holder.map(|holder| holder.key), task_verbs::ACCEPT, &TaskRef { task }, home());
    task
}

/// The done result of the try `holder` (`None`: the Owner) holds, through the real `tasks.finish`.
fn finish(vault: &mut Vault, holder: Option<&LetIn>, task: Id) {
    let args = FinishArgs { task, attempt: None, result: "it is done".into(), behind: None, judged: None };
    let _: TaskMoved = vault.done_by(holder.map(|holder| holder.key), task_verbs::FINISH, &args, home());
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

fn occurrences(vault: &mut Vault, id: Id) -> Vec<OccurrenceSeen> {
    let seen: Occurrences = vault.owner(verbs::OCCURRENCES, &PromiseRef { promise: id }, home());
    seen.occurrences
}

fn state_of(vault: &mut Vault, id: Id) -> PromiseSeen {
    vault.owner(verbs::GET, &PromiseRef { promise: id }, home())
}

/// Ticks, with no refusal: the core tells no feed gap with nothing in it after an erase or quiet weeks (need C-3).
fn ticks_with_no_refusal(vault: &mut Vault) {
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "no refusal: {refusals:?}");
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

// Loss: the one who owes ends his own debt on a record he wrote himself, without the counterpart's word.
#[test]
fn a_release_on_the_debtors_own_word_about_the_promise_is_refused() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let due = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, promise(WORDS, ben.person.into(), due), Vec::new());
    let own_word_about_it = record(&mut vault, "I say it is released", &[(FIELD_RELEASES, made.promise.to_hex())]);
    let release = refused(vault.owner_answer(verbs::RELEASE, &ReleaseArgs { promise: made.promise, word: Some(own_word_about_it) }, home()));
    assert_eq!(release.word, words::NO_EVIDENCE);
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Open);
}
