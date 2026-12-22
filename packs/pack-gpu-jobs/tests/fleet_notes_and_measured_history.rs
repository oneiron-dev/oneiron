//! Notes on runs, and the measured history of them, across two paired machines through the base host: what a note may
//! not touch and whose name it carries, and what a page of the history tells, and to whom.

#[allow(dead_code)]
mod fleet_runs;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{BlobHash, ByteRange, Change, Op, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall,
};
use core_store::Store;
use fleet_runs::{Rig, facet, id, merged, set_vault, world};
use pack_gpu_jobs::fleet::REPORT;
use pack_gpu_jobs::fleet::history::{
    HISTORY, HistoryAsk, HistoryAt, HistoryPage, HistoryWhat, KeySeen, NOTE, NOTE_CONFLICT, NOTES,
    NoteAbout, NoteArgs, NoteRef, NoteRow, RunPins, RunRecord, RunRetry, SourceState,
};
use pack_gpu_jobs::fleet::measured::{MEASURED, Measured, Peaks, Reported, Sampled};
use pack_gpu_jobs::forms::{AttemptPhase, End, OrderOutcome, OrderState, waits};
use pack_gpu_jobs::{PACK, body, declaration, kinds, pin, verbs, words};
use proofs_host::{decode, done, refused};
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::num::NonZeroU32;

type Rows = BTreeMap<RowKey, Row>;

/// Every row of the pack as home stores it.
fn rows(rig: &mut Rig) -> Rows {
    let rows = rig.home.stored_rows();
    rig.home.reopen();
    let own = rows
        .into_iter()
        .filter(|(key, _)| key.table.is_under(&PACK));
    own.collect()
}

fn note(order: Id, attempt: Option<u16>, about: NoteAbout, text: &str, replay: &str) -> NoteArgs {
    NoteArgs {
        order,
        attempt,
        about,
        text: text.into(),
        replay: id(replay),
    }
}

fn end(cause: Name, exit: Option<i32>, occupied_ms: u64) -> End {
    End {
        cause,
        occupied_ms,
        exit,
        checkpoint: None,
    }
}

fn sampled(key: Id, peaks: Peaks, samples: u32, first: u64, last: u64) -> Sampled {
    Sampled {
        key,
        peaks,
        samples: NonZeroU32::new(samples).unwrap(),
        first: Moment(first),
        last: Moment(last),
    }
}

/// A note is its author's word beside a run and nothing more. Who wrote it and when are the Gate's, one telling
/// stands once, the act changes one row, wakes nothing and leaves the end to the machine; it goes with its order.
#[test]
fn progress_and_outcome() {
    let mut rig = Rig::open();
    let (a, node) = (facet("a"), rig.node_id);
    rig.serve();
    let order = rig.order("train", node, a);
    let elsewhere = rig.order("not hers", node, facet("b"));
    rig.place();
    rig.serve();
    rig.serve();
    let bea = rig.member("Bea", a, &[NOTE, HISTORY]);
    let author = Holder::person(bea.person);

    let before = rows(&mut rig);
    rig.home.ticks(8);
    let progress = note(order, Some(1), NoteAbout::Progress, "epoch 3 of 10", "r1");
    let told = rig.home.call_as(&bea.key, NOTE, &progress, a);
    let (answer, receipt) = done(told, &NOTE);
    let NoteRef { note: first } = decode(&answer);
    // The Gate's own tick alone follows it, and that changes no row.
    for run in rig.home.ticks(8) {
        assert_eq!((run.verb.as_str(), run.changed), ("gate.tick", vec![]));
    }
    let after = rows(&mut rig);
    let same = |key: &RowKey| before.get(key) == after.get(key);
    assert!(before.keys().all(same), "no row that stood has changed");
    let new: Vec<_> = after.iter().filter(|(key, _)| !same(key)).collect();
    let [(key, row)] = new[..] else {
        panic!("one new row: {new:?}")
    };
    // Beside what the Gate keeps of any signed call, the act changed that row alone: none of Talk's, none of a report.
    let mut changed = receipt.changed;
    changed.retain(|key| {
        !["gate.", "grant."]
            .iter()
            .any(|own| key.table.as_str().starts_with(own))
    });
    assert_eq!(changed, [(*key).clone()]);
    let kept: NoteRow = row.read_in_form().unwrap();
    let NoteArgs { text, replay, .. } = progress.clone();
    let expected = NoteRow {
        author,
        attempt: Some(1),
        about: NoteAbout::Progress,
        text,
        at: receipt.at,
        replay,
    };
    assert_eq!((&key.table, kept), (&NOTES, expected));

    // Told again it stands once. Other words under its replay id are refused; another author's id is their own.
    let again: NoteRef = rig.home.done_by(Some(bea.key), NOTE, &progress, a);
    assert_eq!(again.note, first);
    let changed = NoteArgs {
        text: "epoch 4 of 10".into(),
        ..progress.clone()
    };
    let conflict = refused(rig.home.call_as(&bea.key, NOTE, &changed, a));
    assert_eq!(conflict.word, NOTE_CONFLICT);
    let owners: NoteRef = rig.home.owner(NOTE, &progress, a);
    assert_ne!(owners.note, first);

    let long = "x".repeat(4_097);
    for (order, attempt, text, word) in [
        (order, Some(2), "not placed", words::NO_SUCH_ATTEMPT),
        (elsewhere, None, "not hers", words::NO_SUCH_ORDER),
        (id("no order"), None, "none", words::NO_SUCH_ORDER),
        (order, None, " ", words::INPUT_UNREADABLE),
        (order, None, long.as_str(), words::INPUT_UNREADABLE),
    ] {
        let wrong = note(order, attempt, NoteAbout::Progress, text, "r2");
        let refusal = refused(rig.home.call_as(&bea.key, NOTE, &wrong, a));
        assert_eq!(refusal.word, word, "{text}");
    }

    // What its author says came of it ends nothing: the run goes on, and its end is its machine's word.
    let claim = note(order, Some(1), NoteAbout::Outcome, "loss 0.1", "r3");
    let _: NoteRef = rig.home.done_by(Some(bea.key), NOTE, &claim, a);
    let run = rig.run(order, 1);
    assert_eq!((run.phase, run.end), (Some(AttemptPhase::Running), None));
    assert_eq!(run.state, Some(OrderState::Placed { n: 1 }));
    let key = rig.key(order, 1);
    let now = rig.node.now();
    let peaks = Peaks {
        ram_mib: Some(10),
        ..Peaks::default()
    };
    rig.report(&[key], vec![sampled(key, peaks, 1, now, now)]);
    rig.scope.end(node, key, words::STOPPED, None, 40_000);
    rig.serve();
    rig.place();
    let run = rig.run(order, 1);
    assert_eq!(run.end, Some(end(words::STOPPED, None, 40_000)));
    let given_up = OrderState::GivenUp {
        why: words::STOPPED,
    };
    assert_eq!(run.state, Some(given_up));

    // The history tells each note with its author, and an author's notes apart.
    let hers = HistoryAsk {
        who: Some(bea.person.0),
        ..merged()
    };
    let page = rig.history_of(&bea, &hers, a);
    let told = page.entries.iter().map(|entry| match &entry.what {
        HistoryWhat::Note(note) => (note.about, note.text.as_str(), note.author),
        run => panic!("she placed no order: {run:?}"),
    });
    let outcome = (NoteAbout::Outcome, "loss 0.1", author);
    let progress = (NoteAbout::Progress, "epoch 3 of 10", author);
    assert_eq!(told.collect::<Vec<_>>(), [outcome, progress]);

    let beside = |rows: Rows| {
        let mut tables: Vec<Name> = rows.into_keys().map(|key| key.table).collect();
        tables.retain(|table| [NOTES, MEASURED].contains(table));
        tables
    };
    assert_eq!(beside(rows(&mut rig)), [MEASURED, NOTES, NOTES, NOTES]);
    rig.home.erase(&RowKey::by_id(kinds::ORDER, order), a);
    rig.sync();
    rig.serve();
    assert!(beside(rows(&mut rig)).is_empty(), "all go with their order");
}

/// What a page holds, what is told of a run, and how what is missing is told.
#[test]
fn measured_log_pages() {
    pages_hold_what_the_caller_is_shown();
    a_run_is_told_with_all_that_is_kept_of_it();
    a_late_an_absent_and_a_lost_part_differ();
}

fn ats(pages: &[HistoryPage]) -> Vec<HistoryAt> {
    let entries = pages.iter().flat_map(|page| &page.entries);
    entries.map(|entry| entry.at).collect()
}

fn sizes(pages: &[HistoryPage]) -> Vec<usize> {
    pages.iter().map(|page| page.entries.len()).collect()
}

/// Every page of `ask`, each asked for with the `next` of the one before it.
fn walk(ask: &HistoryAsk, mut read: impl FnMut(&HistoryAsk) -> HistoryPage) -> Vec<HistoryPage> {
    let mut pages = vec![read(ask)];
    while let Some(next) = pages.last().and_then(|page| page.next) {
        assert_eq!(ats(&pages).last(), Some(&next), "a page names what it told");
        let after = Some(next);
        pages.push(read(&HistoryAsk {
            after,
            ..ask.clone()
        }));
    }
    pages
}

fn counted(ask: HistoryAsk, count: u32) -> HistoryAsk {
    HistoryAsk {
        count: Some(count),
        ..ask
    }
}

/// Thirty-six runs of one moment, three of them where Bea is no member: the defaults, the one order, the filters
/// before the limit, and no trace of what a caller is not shown.
fn pages_hold_what_the_caller_is_shown() {
    let mut rig = Rig::open();
    let (a, b) = (facet("a"), facet("b"));
    let (home, node) = (rig.home_id, rig.node_id);
    rig.serve();
    let bea = rig.member("Bea", a, &[HISTORY, verbs::ORDER_PLACE]);
    let cid = rig.member("Cid", b, &[HISTORY]);
    for (many, on, at) in [(21, home, a), (10, node, a), (3, home, b)] {
        for n in 0..many {
            rig.order(&format!("{on} {n}"), on, at);
        }
    }
    let key = b"run-7".to_vec();
    let keyed = (rig.asked("under her key", node, a), key.clone());
    let under_her_key: OrderOutcome =
        rig.home
            .done_by(Some(bea.key), verbs::ORDER_PLACE, &keyed, a);
    let plain = rig.asked("with no key", home, a);
    let _: OrderOutcome = rig
        .home
        .done_by(Some(bea.key), verbs::ORDER_PLACE, &plain, a);
    rig.place();
    rig.serve();

    let pages = walk(&merged(), |ask| rig.history(ask));
    assert_eq!(sizes(&pages), [30, 6], "thirty merged by default");
    let all = ats(&pages);
    let mut ordered = all.clone();
    ordered.sort_by_key(|at| (Reverse(at.at), at.machine, at.order, at.attempt, at.event));
    assert_eq!(all, ordered);
    let moments: Vec<Moment> = all.iter().map(|at| at.at).collect();
    assert!(moments.iter().all(|at| *at == moments[0]), "one pass");
    let small = walk(&counted(merged(), 7), |ask| rig.history(ask));
    assert_eq!(
        (sizes(&small), ats(&small)),
        (vec![7, 7, 7, 7, 7, 1], all.clone())
    );

    // Local is what this machine ran, on whichever machine it is asked.
    let local = HistoryAsk::default();
    let at_home = walk(&local, |ask| rig.history(ask));
    assert_eq!(sizes(&at_home), [20, 5], "twenty local by default");
    let on_node = rig.node.as_this_machine(HISTORY, &local, world());
    let on_node: HistoryPage = decode(&done(on_node, &HISTORY).0);
    assert_eq!(on_node.entries.len(), 11);
    for (page, machine) in [(&at_home[0], home), (&on_node, node)] {
        assert!(
            page.entries
                .iter()
                .all(|one| one.at.machine == Some(machine))
        );
        let sources: Vec<Id> = page.sources.iter().map(|one| one.machine).collect();
        assert_eq!(sources, [machine]);
    }

    // Bea's pages are as full as if the others' runs were not there, and a cursor laid on one of those tells nothing.
    let hers = walk(&merged(), |ask| rig.history_of(&bea, ask, a));
    assert_eq!(sizes(&hers), [30, 3]);
    let hers = ats(&hers);
    let hidden: Vec<_> = all.iter().filter(|at| !hers.contains(at)).collect();
    assert_eq!(hidden.len(), 3);
    for at in hidden {
        let own_before = all.iter().take_while(|one| *one != at);
        let own_before = own_before.filter(|one| hers.contains(one)).last();
        let mut page_after = |after: Option<HistoryAt>| {
            let ask = HistoryAsk { after, ..merged() };
            let page = rig.history_of(&bea, &counted(ask, 2), a);
            (page.entries, page.next)
        };
        assert_eq!(page_after(Some(*at)), page_after(own_before.copied()));
    }
    let his = rig.history_of(&cid, &merged(), b);
    assert_eq!((his.entries.len(), his.next), (3, None));
    let sources: Vec<Id> = his.sources.iter().map(|one| one.machine).collect();
    assert_eq!(
        sources,
        [home],
        "no machine is named that ran nothing of his"
    );

    // Both filters choose before a page is cut.
    let who = Some(bea.person.0);
    let by_her = HistoryAsk { who, ..merged() };
    let by_her = walk(&counted(by_her, 1), |ask| rig.history(ask));
    assert_eq!(sizes(&by_her), [1, 1]);
    let key = Some(key);
    let by_key = HistoryAsk { key, ..merged() };
    let of_her_key = HistoryAsk {
        who,
        ..by_key.clone()
    };
    for found in [
        rig.history_of(&bea, &counted(by_key.clone(), 1), a),
        rig.home.owner(HISTORY, &counted(of_her_key, 1), a),
    ] {
        let orders: Vec<Id> = found.entries.iter().map(|one| one.at.order).collect();
        assert_eq!(orders, [under_her_key.order]);
        assert_eq!((found.key, found.next), (Some(KeySeen::Found), None));
    }
    let owners: HistoryPage = rig.home.owner(HISTORY, &by_key, a);
    let elsewhere = rig.history_of(&cid, &by_key, b);
    for absent in [owners, elsewhere] {
        let told = (absent.key, absent.entries.len());
        assert_eq!(told, (Some(KeySeen::Absent), 0), "a key is its caller's");
    }
    for count in [0, 257] {
        let ask = counted(merged(), count);
        let refusal = refused(rig.home.owner_answer(HISTORY, &ask, a));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    }
}

/// One order that waits, runs, fails, is tried again and succeeds: each run with its own wait, start, end, pins,
/// receipts and measurement, whatever else a report names.
fn a_run_is_told_with_all_that_is_kept_of_it() {
    let mut rig = Rig::open();
    let (a, node) = (facet("a"), rig.node_id);
    set_vault(&mut rig.home, waits::AFTER_MS, Value::Int(60_000));
    let asked = rig.asked("train", node, a);
    let placed = rig.home.owner_answer(verbs::ORDER_PLACE, &asked, a);
    let (answer, ordered) = done(placed, &verbs::ORDER_PLACE);
    let OrderOutcome { order, .. } = decode(&answer);
    // The node has not served yet: the order waits long enough to be told, then runs.
    rig.place();
    rig.later(60_000);
    rig.place();
    rig.serve();
    rig.place();
    rig.serve();
    rig.serve();

    let key = rig.key(order, 1);
    let from = rig.node.now();
    let first = Peaks {
        ram_mib: Some(900),
        vram_mib: None,
        power_mw: Some(250_000),
        temperature_c: Some(61),
    };
    rig.later(25_000);
    let unknown = sampled(id("no attempt"), first, 6, from, from + 25_000);
    let first = Sampled { key, ..unknown };
    rig.report(&[key], vec![first, unknown]);
    let second = Peaks {
        ram_mib: Some(700),
        vram_mib: None,
        power_mw: Some(300_000),
        temperature_c: None,
    };
    rig.later(25_000);
    rig.report(
        &[key],
        vec![sampled(key, second, 5, from + 30_000, from + 50_000)],
    );
    let turned = sampled(key, second, 1, from + 9, from + 8);
    let turned = Reported::new(rig.sample(&[key]), vec![turned]);
    let refusal = refused(rig.node.as_this_machine(REPORT, &turned, world()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    rig.scope.end(node, key, words::EXITED, Some(3), 100_000);
    rig.serve();
    rig.place();
    // The last look came home after the end: the run is not running any more, and it was in the report before.
    let last = Peaks {
        ram_mib: Some(950),
        ..Peaks::default()
    };
    rig.later(5_000);
    rig.report(
        &[],
        vec![sampled(key, last, 1, from + 55_000, from + 55_000)],
    );
    rig.serve();
    let waiting = rig.run(order, 1);
    assert!(matches!(waiting.state, Some(OrderState::Open { .. })));
    assert!(waiting.retry.not_before.is_some() && waiting.retry.next.is_none());

    rig.later(31_000);
    rig.report(&[], Vec::new());
    rig.publish();
    rig.place();
    rig.serve();
    let second_key = rig.key(order, 2);
    rig.scope
        .end(node, second_key, words::EXITED, Some(0), 7_000);
    rig.serve();
    rig.place();

    let (one, two) = (rig.run(order, 1), rig.run(order, 2));
    assert_eq!((one.record, two.record), (RunRecord::Kept, RunRecord::Kept));
    assert_eq!(one.end, Some(end(words::EXITED, Some(3), 100_000)));
    assert_eq!(two.end, Some(end(words::EXITED, Some(0), 7_000)));
    assert_eq!(one.state, Some(OrderState::Done));
    let next = |next| RunRetry {
        next,
        not_before: None,
    };
    assert_eq!((&one.retry, &two.retry), (&next(Some(2)), &next(None)));
    assert_eq!(one.ordered_at, ordered.at);
    assert!(one.placed_at > Some(one.ordered_at) && one.started_at >= one.placed_at);
    let own_waits = one.waits.iter().filter(|wait| !wait.queue).count();
    assert_eq!((own_waits, two.waits.len()), (1, 0));
    let pins = RunPins {
        workload: asked.workload,
        pin: Some(pin::digest(&fleet_runs::pin("train"))),
    };
    assert_eq!((&one.pins, &two.pins), (&pins, &pins));
    assert_eq!(one.receipts.ordered, ordered.id.0);
    assert!(one.receipts.placed.is_some() && one.receipts.placed != two.receipts.placed);
    assert!(one.receipts.attempt.is_some() && one.receipts.measured.is_some());

    // The highest of each report, and what no report could read stays unread. Twelve looks of five seconds each stand
    // for sixty of the run's hundred.
    let measured = Measured {
        peaks: Peaks {
            ram_mib: Some(950),
            vram_mib: None,
            power_mw: Some(300_000),
            temperature_c: Some(61),
        },
        samples: NonZeroU32::new(12).unwrap(),
        first: Moment(from),
        last: Moment(from + 55_000),
        period_ms: 5_000,
        covered_ms: 60_000,
    };
    assert_eq!(
        (one.measured, one.covered_permille),
        (Some(measured), Some(600))
    );
    assert_eq!((two.measured, two.covered_permille), (None, Some(0)));
    let named = rig.node.tables_holding(id("no attempt").as_bytes());
    assert!(
        named.is_empty(),
        "a key no machine runs is kept nowhere: {named:?}"
    );
}

/// The pack's body handed the pack's rows alone, on the machine `.0`, to the Owner `.1`.
struct OnRows(Id, Id);

impl CoreCalls for OnRows {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        let identity = (Some(id("vault")), self.0);
        InnerCall::Done(postcard::to_allocvec(&identity).unwrap())
    }
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Ok(vec![self.1])
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        unreachable!("the history calls no port")
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!("the history calls no port")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!("the history keeps nothing")
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!("the history reads rows alone")
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        unreachable!("the history reads rows alone")
    }
}

/// The Owner's history from `rows`. No verb loses a row, so a test that needs one lost leaves it out here.
fn history_from(
    rows: Rows,
    core: &OnRows,
    at: Moment,
    place: Place,
    ask: &HistoryAsk,
) -> HistoryPage {
    let (store, mut write) = Store::open_in_memory();
    let ops = rows.into_iter().map(|(key, row)| Op::Put { key, row });
    let change = Change {
        expects: Vec::new(),
        ops: ops.collect(),
    };
    write.apply(change).unwrap();
    let actor = Holder::person(core.1);
    let settings = declaration().keys.into_iter();
    let cx = ActContext {
        actor,
        for_whom: actor,
        place,
        at,
        act: id("act"),
        settings: settings.map(|key| (key.name, key.default)).collect(),
        scope: ScopeValue::nothing(actor.id, at),
    };
    let frame = ActInput {
        args: postcard::to_allocvec(ask).unwrap(),
        ..ActInput::default()
    };
    let answer = body().call(&HISTORY, &cx, &store.snapshot(), &frame.encode(), core);
    decode(&answer.unwrap().output)
}

/// A machine that is not heard, a key that names nothing and a row that is gone are three different answers.
fn a_late_an_absent_and_a_lost_part_differ() {
    let mut rig = Rig::open();
    let (a, node) = (facet("a"), rig.node_id);
    rig.serve();
    let run_1 = b"run-1".to_vec();
    let keyed = (rig.asked("done", node, a), run_1.clone());
    let OrderOutcome { order, .. } = rig.home.owner(verbs::ORDER_PLACE, &keyed, a);
    rig.place();
    rig.serve();
    let key = rig.key(order, 1);
    rig.scope.end(node, key, words::EXITED, Some(0), 5_000);
    rig.serve();
    rig.place();

    let ask = |key: &[u8]| HistoryAsk {
        key: Some(key.to_vec()),
        ..merged()
    };
    let by_key = ask(&run_1);
    let whole: HistoryPage = rig.home.owner(HISTORY, &by_key, a);
    assert_eq!((whole.key, whole.entries.len()), (Some(KeySeen::Found), 1));
    let state = |page: &HistoryPage, machine: Id| {
        let source = page.sources.iter().find(|one| one.machine == machine);
        source.unwrap().state
    };
    assert_eq!(state(&whole, node), SourceState::Whole);
    let absent: HistoryPage = rig.home.owner(HISTORY, &ask(b"run-2"), a);
    assert_eq!(
        (absent.key, absent.entries.len()),
        (Some(KeySeen::Absent), 0)
    );

    // Rows that are gone while others prove that they stood.
    let owner = rig.home.owner_person().0;
    let core = OnRows(rig.home_id, owner);
    let now = Moment(rig.home.now());
    let kept = rows(&mut rig);
    let without = |table: Option<Name>| {
        let mut rows = kept.clone();
        rows.retain(|key, _| Some(&key.table) != table.as_ref());
        history_from(rows, &core, now, a, &by_key)
    };
    let record = |page: &HistoryPage| match &page.entries[..] {
        [one] => match &one.what {
            HistoryWhat::Run(run) => run.record,
            note => panic!("there is no note: {note:?}"),
        },
        other => panic!("one run: {other:?}"),
    };
    let nothing_lost = without(None);
    assert_eq!(nothing_lost.entries, whole.entries);
    for table in [kinds::ATTEMPT, kinds::PLACEMENT] {
        let page = without(Some(table));
        assert_eq!(
            (record(&page), page.key),
            (RunRecord::Lost, Some(KeySeen::Found))
        );
        assert_eq!(state(&page, node), SourceState::Lost);
        assert_eq!(state(&page, rig.home_id), SourceState::Whole);
    }
    let no_order = without(Some(kinds::ORDER));
    assert_eq!(
        (no_order.key, no_order.entries.len()),
        (Some(KeySeen::Lost), 0)
    );

    // The node goes silent with an order placed on it: nothing is lost, and nothing says that it began.
    let late = rig.order("late", node, a);
    rig.place();
    rig.later(7_200_001);
    let page = rig.history(&merged());
    assert_eq!(state(&page, node), SourceState::Partial);
    assert_eq!(state(&page, rig.home_id), SourceState::Whole);
    assert_eq!(rig.run(late, 1).record, RunRecord::Awaited);
    assert_eq!(rig.run(order, 1).record, RunRecord::Kept);

    // An erase loses nothing: what was erased is absent.
    rig.home.erase(&RowKey::by_id(kinds::ORDER, order), a);
    let erased: HistoryPage = rig.home.owner(HISTORY, &by_key, a);
    assert_eq!(
        (erased.key, erased.entries.len()),
        (Some(KeySeen::Absent), 0)
    );
}
