//! The refresh's label sweep and the armed close, through the body's own entries over a stand-in of the view and of
//! Memory: no answer can land in a real vault while the core offers no typed decision (need G9), so no window
//! exists there; here a window, its answer and the facts about its unit stand as rows, and the body is called as the
//! pack's own job (or by hand) would call it. The stand-in records each row the body puts with the sources it names.

use crate::body::labels::{label_key, window_key};
use crate::body::{entity_key, version_key};
use crate::criteria::QuestionCriteria;
use crate::forms::{AnswerForm, AnswerRoute, AnswerType, Keeping, QuestionAuthored, VersionRow, WindowClosed, WindowRow, question_name};
use crate::outcome_binding::{OutcomeBinding, OutcomeSource, SILENCE_OUTCOME};
use crate::{PACK, StandqBody, kinds, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::rows::memory::{
    ApprovalState, BeliefState, ClaimBody, ClaimId, EntityBody, EntityId, Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, Source, WriteContext, Writer, WriterClass, claim_key,
};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue, Window};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, Stamp, View, Want};
use core_pack_api::{ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall};
use std::cell::RefCell;
use std::collections::BTreeMap;

const TEST: Purpose = Purpose::new("standq.sweep_test");
const FACT: Name = Name::new("crm.fact");
/// The window's end: the answer at 1,000 ms, a horizon of 60 s.
const ENDS_AT: Moment = Moment(61_000);

fn id(n: u64) -> Id {
    Id::of(TEST, &[&n.to_be_bytes()])
}
fn owner() -> Id {
    id(7)
}
fn member() -> Id {
    id(9)
}
fn place() -> Place {
    Place::whole_world(id(50))
}
fn unit() -> EntityId {
    EntityId(id(1))
}
fn question() -> EntityId {
    EntityId(id(2))
}
fn answer() -> Id {
    id(20)
}

/// The rows a body's view gives, and the puts of its answers applied over them.
#[derive(Default)]
struct Rows(BTreeMap<RowKey, Row>);

impl View for Rows {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.iter().filter(|(k, _)| &k.table == table && k.key.starts_with(prefix)).map(|(k, r)| (k.key.clone(), r.clone())).collect()
    }
    fn seq(&self) -> u64 {
        0
    }
}

impl Rows {
    fn put<T: serde::Serialize>(&mut self, draft: Draft, _: &T) {
        let stamp = Stamp { who: id(0), when: Moment(0), basis: id(0), machine: id(0) };
        let (key, row) = draft.stamped(&stamp);
        self.0.insert(key, row);
    }
    fn apply(&mut self, batch: &Batch) {
        for want in &batch.wants {
            if let Want::Put(draft) = want {
                self.put(draft.clone(), &());
            }
        }
    }
}

/// Memory and the core as the sweep reaches them: the reads give every row of the view (the pack's own job reads
/// under its vault-wide Grant), and a put of a table row is recorded with the sources it names.
struct Stand {
    owners: Vec<Id>,
    written_from: RefCell<BTreeMap<RowKey, Vec<RowKey>>>,
}

impl MemoryCalls for Stand {
    fn put_record(&self, _: &dyn View, _: &KindDecl, _: &WriteContext, _: NewRecord) -> Result<(RecordId, Batch), Refusal> {
        Err(Refusal::new(Name::new("memory.move_not_made"), "no record in this test"))
    }
    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        Err(Refusal::new(Name::new("memory.move_not_made"), "no archive in this test"))
    }
    fn put_table_row(&self, _: &dyn View, _: &KindDecl, _: &WriteContext, row: Draft, written_from: &[RowKey]) -> Result<Batch, Refusal> {
        self.written_from.borrow_mut().insert(row.key.clone(), written_from.to_vec());
        Ok(Batch::new().put(row))
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        view.get(key)
    }
    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        let all = view.scan(table, b"").into_iter().filter(|(_, row)| filter.kinds.is_empty() || filter.kinds.contains(&row.kind));
        let seen = all.map(|(key, row)| Seen { key: RowKey::new(table.clone(), key), row });
        if limit == 0 { seen.collect() } else { seen.take(limit).collect() }
    }
    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        Vec::new()
    }
}

impl CoreCalls for Stand {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(Name::new("gate.no_such_verb"), "no inner call in this test"))
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(Refusal::new(Name::new("gate.no_such_port"), "no port in this test"))
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(Name::new("gate.no_blob"), "no bytes in this test"))
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(Name::new("gate.no_blob"), "no bytes in this test"))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Ok(self.owners.clone())
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<core_pack_api::PortAnswer> {
        None
    }
}

fn binding() -> OutcomeBinding {
    OutcomeBinding {
        source: OutcomeSource::Claim { predicate: "deal.result".into() },
        horizon: 60,
        mapping: [("won".to_string(), true), ("lost".to_string(), false), (SILENCE_OUTCOME.to_string(), false)].into_iter().collect(),
        weight_permille: 800,
        linked_by: None,
    }
}

fn claim(predicate: &str, value: &str, holds_from: u64) -> ClaimBody {
    ClaimBody {
        subject: unit(),
        predicate: Name::parse(predicate).expect("a predicate"),
        value: value.into(),
        holds: Window { from: Some(Moment(holds_from)), until: None },
        believed: Window { from: Some(Moment(holds_from)), until: None },
        writer: Writer { id: id(8), class: WriterClass::Human },
        source: Source::UserStated,
        level: 0,
        belief: BeliefState::Believed,
        approval: ApprovalState::Approved,
        supersedes: None,
        replaced_by: None,
    }
}

/// A question of `asker` with a binding, one answer of it about the unit at 1,000 ms, and its open window.
fn standing(asker: Id) -> Rows {
    let mut rows = Rows::default();
    let entity = EntityBody { kind: kinds::QUESTION, label: "Will this deal close?".into(), fields: Default::default(), level: 0 };
    rows.put(Draft::of(entity_key(&question()), kinds::QUESTION, place(), &entity), &());
    let criteria = QuestionCriteria { yes_if_all: Vec::new(), no_if_any: Vec::new(), not_a_reason_to_say_no: Vec::new() };
    let version = VersionRow {
        question: question(),
        version: 1,
        entity: question(),
        answer: AnswerForm::YesNo,
        criteria,
        units: vec![unit()],
        joins: Vec::new(),
        keeping: Keeping::Once,
        binding: Some(binding()),
        written_at: Moment(0),
        asker,
    };
    rows.put(Draft::in_form(version_key(&question(), 1), kinds::VERSION, place(), &version).expect("a form"), &());
    let said = claim(&format!("{}.v1", question_name(&question())), "yes", 1_000);
    rows.put(Draft::of(claim_key(unit(), ClaimId(answer())), kinds::ANSWER, place(), &said), &());
    let window = WindowRow {
        answer: answer(),
        unit: unit(),
        question: question(),
        version: 1,
        ends_at: ENDS_AT,
        closed_at: None,
        fact_came: false,
        chance_permille: 700,
        route: AnswerRoute::Rule,
        model: id(30),
        policy: 1,
        yes_no: Some(true),
    };
    rows.put(Draft::in_form(window_key(&question(), 1, &answer()), kinds::WINDOW, place(), &window).expect("a form"), &());
    rows
}

/// A fact about the unit, recorded (as a claim of another pack's kind) with the moment it holds from.
fn fact(rows: &mut Rows, n: u64, value: &str, holds_from: u64) -> RowKey {
    let key = claim_key(unit(), ClaimId(id(100 + n)));
    rows.put(Draft::of(key.clone(), FACT, place(), &claim("deal.result", value, holds_from)), &());
    key
}

fn act(actor: Holder, for_whom: Holder, at: u64) -> ActContext {
    ActContext { actor, for_whom, place: place(), settings: Default::default(), at: Moment(at), act: id(at), scope: ScopeValue::nothing(actor.id, Moment(at)) }
}

fn own_job(at: u64) -> ActContext {
    act(pack_holder(&PACK), pack_holder(&PACK), at)
}

fn frame<T: serde::Serialize>(args: &T) -> Vec<u8> {
    ActInput { args: postcard::to_allocvec(args).expect("encodes"), ..ActInput::default() }.encode()
}

/// The pack's own job runs a refresh at `at`; its puts are applied to the rows.
fn refresh(rows: &mut Rows, stand: &Stand, cx: &ActContext) {
    let answer = StandqBody::new().call(&verbs::REFRESH, cx, rows, &frame(&()), stand).expect("the refresh is done");
    rows.apply(&answer.batch);
}

fn window(rows: &Rows) -> WindowRow {
    rows.get(&window_key(&question(), 1, &answer())).expect("the window stands").read_in_form().expect("a window")
}

fn labels(rows: &Rows) -> Vec<RowKey> {
    rows.0.keys().filter(|k| k.table == kinds::TABLE_LABEL).cloned().collect()
}

fn stand(owners: Vec<Id>) -> Stand {
    Stand { owners, written_from: RefCell::new(BTreeMap::new()) }
}

/// Piece A, its second half (the old arrival's FIX 7461: the principal's read is judged first): while a job's act
/// does not run with its asker's view (need G12), the job's sweep leaves every window of a question whose asker is no
/// Owner, as the job's ask does (CHOICE[STANDQ-G3]): a fact the member may not read labels nothing, closes nothing,
/// and takes no label by silence from them.
#[test]
fn the_jobs_sweep_leaves_the_window_of_a_question_whose_asker_is_no_owner() {
    let mut rows = standing(member());
    fact(&mut rows, 1, "won", 30_000);
    let stand = stand(vec![owner()]);
    refresh(&mut rows, &stand, &own_job(70_000));
    assert!(labels(&rows).is_empty(), "no label of the member's answer: {:?}", labels(&rows));
    assert_eq!(window(&rows).closed_at, None, "the window is left as it was");
    assert!(stand.written_from.borrow().is_empty(), "nothing was put");
}

/// Piece A, its first half: a window's row that says a fact came names that fact among its sources, so the view
/// shows the row only to a reader of the fact (`ReaderRule::ReadersOfSources`), and an erase of the fact takes it.
#[test]
fn a_window_a_fact_came_in_names_that_fact_among_its_sources() {
    let mut rows = standing(owner());
    let won = fact(&mut rows, 1, "won", 30_000);
    let stand = stand(vec![owner()]);
    refresh(&mut rows, &stand, &own_job(70_000));
    let closed = window(&rows);
    assert!(closed.fact_came && closed.closed_at == Some(Moment(70_000)));
    let sources = stand.written_from.borrow().get(&window_key(&question(), 1, &answer())).cloned().expect("the window was put");
    assert!(sources.contains(&won), "the fact is a source of the window: {sources:?}");
    assert!(sources.contains(&claim_key(unit(), ClaimId(answer()))), "and the answer");
}

/// The armed close, called as `standq.close` with a window's key.
fn close(rows: &Rows, stand: &Stand, cx: &ActContext) -> Result<core_pack_api::Answer, Refusal> {
    StandqBody::new().call(&verbs::CLOSE, cx, rows, &frame(&window_key(&question(), 1, &answer())), stand)
}

/// Piece B: `standq.close` is the pack's own act, for a window that is due: an Owner's call by hand with a window's
/// key, and the own job before the window's end, are refused and write nothing; the own job at the end closes it.
#[test]
fn standq_close_by_hand_or_before_the_windows_end_is_refused_and_writes_nothing() {
    let rows = standing(owner());
    let stand = stand(vec![owner()]);
    let by_hand = act(Holder::person(owner()), Holder::person(owner()), 70_000);
    for cx in [by_hand, own_job(40_000)] {
        let refusal = close(&rows, &stand, &cx).expect_err("refused");
        assert_eq!(refusal.word, crate::words::WINDOW_NOT_DUE);
    }
    assert!(stand.written_from.borrow().is_empty(), "nothing was put");
    let closed = close(&rows, &stand, &own_job(70_000)).expect("the own job closes a due window");
    let output: WindowClosed = postcard::from_bytes(&closed.output).expect("its form");
    assert!(output.closed && output.labelled_by_silence, "no fact came and the binding maps silence");
}

/// Piece C, the old rule (`Q/windows.rs` `close_due_outcome_windows`, `Q/arrival.rs` `project_deferred_outcomes`):
/// a fact inside the window labels the answer whenever it is recorded, and a window closes at its end, not at its
/// first fact. A second fact inside the window gets its own label; at the end the window closes naming both.
#[test]
fn a_window_closes_at_its_end_and_every_fact_inside_it_labels_the_answer() {
    let mut rows = standing(owner());
    let stand = stand(vec![owner()]);
    let won = fact(&mut rows, 1, "won", 30_000);
    refresh(&mut rows, &stand, &own_job(40_000));
    assert_eq!(labels(&rows), vec![label_key(&question(), 1, &answer(), &id(101))]);
    assert_eq!(window(&rows).closed_at, None, "the window is open until its end");
    let lost = fact(&mut rows, 2, "lost", 50_000);
    refresh(&mut rows, &stand, &own_job(70_000));
    assert_eq!(labels(&rows).len(), 2, "the later fact inside the window labels the answer too");
    let closed = window(&rows);
    assert!(closed.fact_came && closed.closed_at == Some(Moment(70_000)));
    let sources = stand.written_from.borrow().get(&window_key(&question(), 1, &answer())).cloned().expect("the window was put");
    assert!(sources.contains(&won) && sources.contains(&lost), "the closed window names both facts: {sources:?}");
}

/// Piece C: a back-dated fact (its moment inside the window) recorded after the window closed by silence still
/// labels the answer, as the old pump labelled it; the window stays closed once, and the label by silence stays.
#[test]
fn a_back_dated_fact_recorded_after_a_close_by_silence_still_labels_the_answer() {
    let mut rows = standing(owner());
    let stand = stand(vec![owner()]);
    refresh(&mut rows, &stand, &own_job(70_000));
    let by_silence = label_key(&question(), 1, &answer(), &answer());
    assert_eq!(labels(&rows), vec![by_silence.clone()], "closed by silence");
    fact(&mut rows, 1, "won", 30_000);
    refresh(&mut rows, &stand, &own_job(80_000));
    let mut expected = vec![by_silence, label_key(&question(), 1, &answer(), &id(101))];
    expected.sort();
    assert_eq!(labels(&rows), expected, "the back-dated fact labels the answer");
    assert_eq!(window(&rows).closed_at, Some(Moment(70_000)), "the window closed once");
    let asked = crate::forms::LabelsAsked { question: Some(question_name(&question())), version: Some(1), after: None };
    let by_hand = act(Holder::person(owner()), Holder::person(owner()), 80_000);
    let read = StandqBody::new().call(&verbs::LABELS, &by_hand, &rows, &frame(&asked), &stand).expect("read");
    let shown: crate::forms::LabelsShown = postcard::from_bytes(&read.output).expect("its form");
    let facts: Vec<Id> = shown.labels.iter().filter_map(|placed| placed.label.as_ref().map(|l| l.fact)).collect();
    assert_eq!(facts, vec![id(101)], "the fact outranks the silence when read (the old `silence_label_read`)");
}

/// Piece E: a unit named twice in a question is refused by the definition's check, with the pack's own word.
#[test]
fn a_question_that_names_a_unit_twice_is_refused() {
    let mut authored = QuestionAuthored {
        words: "Will this deal close?".into(),
        answer_type: AnswerType::YesNo,
        criteria: Default::default(),
        units: vec![unit(), EntityId(id(3)), unit()],
        joins: Vec::new(),
        keeping: Keeping::Once,
        binding: None,
    };
    assert_eq!(crate::body::question::check(&authored).expect_err("refused").word, crate::words::UNIT_NAMED_TWICE);
    authored.units.pop();
    assert!(crate::body::question::check(&authored).is_ok());
}

/// G, the old hold (`Q/refresh.rs` `refresh_due_questions_with`, `Q/refresh/pump.rs` `hold_failed`): only a question
/// whose refresh FAILED waits `standq.refresh.retry` seconds; a refresh whose units were not evaluated, with no
/// failure, is a refresh done (the units wait for the next run).
#[test]
fn only_a_failed_refresh_holds_its_question() {
    use crate::body::asking::head_after_refresh;
    use crate::forms::{HeadRow, QuestionState};
    let head = HeadRow { question: question(), version: 1, state: QuestionState::Running, last_refresh: None, retry_at: None };
    let done = head_after_refresh(head, false, Moment(5_000), 300);
    assert_eq!((done.last_refresh, done.retry_at), (Some(Moment(5_000)), None), "not evaluated is no failure");
    let failed = head_after_refresh(head, true, Moment(5_000), 300);
    assert_eq!((failed.last_refresh, failed.retry_at), (None, Some(Moment(305_000))));
}

/// G, the claim read of the sweep: a unit with more claims than one page (`FACTS_PAGE`) is read page after page until
/// its prefix ends, so a bound fact that sorts after the first page still labels the answer (no cut that would
/// close the window by silence and write a wrong label).
#[test]
fn a_fact_past_the_first_page_of_a_units_claims_still_labels_the_answer() {
    use crate::body::labels::FACTS_PAGE;
    let mut rows = standing(owner());
    let mut keys: Vec<(RowKey, u64)> = (0..=FACTS_PAGE as u64).map(|n| (claim_key(unit(), ClaimId(id(1_000_000 + n))), n)).collect();
    keys.sort();
    let (last, _) = keys.pop().expect("one more than a page");
    for (key, _) in keys {
        rows.put(Draft::of(key, FACT, place(), &claim("deal.note", "a note", 30_000)), &());
    }
    rows.put(Draft::of(last.clone(), FACT, place(), &claim("deal.result", "won", 30_000)), &());
    let stand = stand(vec![owner()]);
    refresh(&mut rows, &stand, &own_job(70_000));
    let closed = window(&rows);
    assert!(closed.fact_came, "the fact past the first page labelled the answer");
    assert_eq!(labels(&rows).len(), 1, "and no label by silence was written");
}

/// Piece D, (4) at the body's door: a version's row is shown only with its entity. A view that does not give the
/// version's entity (a reader who may not read it) gets the question as one that is not there.
#[test]
fn a_version_whose_entity_the_view_does_not_give_is_shown_as_not_there() {
    let mut rows = standing(owner());
    let stand = stand(vec![owner()]);
    let cx = act(Holder::person(owner()), Holder::person(owner()), 1_000);
    assert!(crate::body::version_of(&cx, &rows, &stand, &question(), 1).is_ok(), "with its entity the version reads");
    rows.0.remove(&entity_key(&question()));
    let refused = crate::body::version_of(&cx, &rows, &stand, &question(), 1).expect_err("no entity, no version");
    assert_eq!(refused.word.as_str(), "standq.no_such_question");
}
