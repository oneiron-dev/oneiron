//! Notes on runs, and the measured history of them, across two paired machines: what a note may not touch and whose
//! name it carries, and what a page of the history tells, and to whom.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Row, RowKey};
use laboratory::*;
use pack_gpu_jobs::fleet::REPORT;
use pack_gpu_jobs::fleet::history::*;
use pack_gpu_jobs::fleet::measured::{MEASURED, Measured, Peaks, Reported, Sampled};
use pack_gpu_jobs::forms::{AttemptPhase, OrderOutcome, OrderState, waits};
use pack_gpu_jobs::{PACK, kinds, pin as pins, verbs, words};
use proofs_host::{decode, done, holds, refused};
use std::cmp::Reverse;
use std::num::NonZeroU32;

/// Every row of the pack as home stores it.
fn rows(rig: &mut Rig) -> Vec<(RowKey, Row)> {
    let mut rows = rig.home.rows_and_reopen();
    rows.retain(|(key, _)| key.table.is_under(&PACK));
    rows
}

fn note(order: Id, attempt: Option<u16>, about: NoteAbout, text: &str, replay: &str) -> NoteArgs {
    let (text, replay) = (text.into(), id(replay));
    NoteArgs {
        order,
        attempt,
        about,
        text,
        replay,
    }
}

fn peaks(ram_mib: u64, power_mw: Option<u64>, temperature_c: Option<u32>) -> Peaks {
    let (ram_mib, vram_mib) = (Some(ram_mib), None);
    Peaks {
        ram_mib,
        vram_mib,
        power_mw: power_mw.map(|n| n as _),
        temperature_c: temperature_c.map(|n| n as _),
    }
}

fn sampled(key: Id, peaks: Peaks, samples: u32, first: u64, last: u64) -> Sampled {
    let samples = NonZeroU32::new(samples).unwrap();
    let (first, last) = (Moment(first), Moment(last));
    Sampled {
        key,
        peaks,
        samples,
        first,
        last,
    }
}

/// A note is its author's word beside a run and nothing more: told again it stands once, it changes its own row
/// alone, the run's end stays its machine's word, and it goes with its order.
#[test]
fn progress_and_outcome() {
    let mut rig = Rig::open();
    let (a, node) = (facet("a"), rig.node_id);
    rig.serve();
    let order = rig.order("train", node, a);
    let elsewhere = rig.order("not hers", node, facet("b"));
    rig.place();
    rig.serve();
    let bea = rig.member("Bea", a, &[NOTE, HISTORY]);
    let before = rows(&mut rig);
    let progress = note(order, Some(1), NoteAbout::Progress, "epoch 3 of 10", "r1");
    let first: NoteRef = rig.home.done_by(Some(bea.key), NOTE, &progress, a);
    let after = rows(&mut rig);
    let new: Vec<_> = after.iter().filter(|row| !before.contains(row)).collect();
    let [(key, row)] = new[..] else {
        panic!("one new row: {new:?}")
    };
    let kept: NoteRow = row.read_in_form().unwrap();
    assert_eq!(
        (&key.table, kept.author),
        (&NOTES, Holder::person(bea.person))
    );

    let again: NoteRef = rig.home.done_by(Some(bea.key), NOTE, &progress, a);
    let owners: NoteRef = rig.home.owner(NOTE, &progress, a);
    assert!(again.note == first.note && owners.note != first.note);
    rig.home.put_setting(NOTE_MAX_BYTES, Value::Int(4_096));
    let long = "x".repeat(4_097);
    for (order, attempt, text, replay, word) in [
        (order, Some(1), "epoch 4 of 10", "r1", NOTE_CONFLICT),
        (order, Some(2), "not placed", "r2", words::NO_SUCH_ATTEMPT),
        (elsewhere, None, "not hers", "r2", words::NO_SUCH_ORDER),
        (order, None, " ", "r2", words::INPUT_UNREADABLE),
        (order, None, &long, "r2", words::INPUT_UNREADABLE),
    ] {
        let wrong = note(order, attempt, NoteAbout::Progress, text, replay);
        let refusal = refused(rig.home.call_as(&bea.key, NOTE, &wrong, a));
        assert_eq!(refusal.word, word, "{text}");
        let names_the_bound = refusal.why.contains(NOTE_MAX_BYTES.as_str());
        assert_eq!(names_the_bound, text == long, "{refusal}");
    }

    // With no bound set a note is as long as its author makes it.
    rig.home.clear_setting(NOTE_MAX_BYTES);
    let claim = note(order, Some(1), NoteAbout::Outcome, &long, "r3");
    let _: NoteRef = rig.home.done_by(Some(bea.key), NOTE, &claim, a);
    let run = rig.run(order, 1);
    assert_eq!((run.phase, run.end), (Some(AttemptPhase::Running), None));
    let (key, now) = (rig.key(order, 1), rig.node.now());
    rig.report(
        &[key],
        vec![sampled(key, peaks(10, None, None), 1, now, now)],
    );
    rig.scope.end(node, key, words::STOPPED, None, 40_000);
    rig.serve();
    rig.place();
    let run = rig.run(order, 1);
    assert_eq!(run.end, Some(end(words::STOPPED, None, 40_000)));
    let why = words::STOPPED;
    assert_eq!(run.state, Some(OrderState::GivenUp { why }));

    let who = Some(bea.person.0);
    let hers = rig.history_of(&bea, &HistoryAsk { who, ..merged() }, a);
    let told = hers.entries.into_iter().map(|entry| match entry.what {
        HistoryWhat::Note(note) => note.text,
        run => panic!("she placed no order: {run:?}"),
    });
    assert_eq!(told.collect::<Vec<_>>(), [&*long, "epoch 3 of 10"]);
    rig.home.erase(&RowKey::by_id(kinds::ORDER, order), a);
    rig.sync();
    rig.serve();
    let beside = rows(&mut rig).into_iter().map(|(key, _)| key.table);
    assert!(
        beside
            .into_iter()
            .all(|table| ![NOTES, MEASURED].contains(&table))
    );
}

fn ats(pages: &[HistoryPage]) -> Vec<HistoryAt> {
    let entries = pages.iter().flat_map(|page| &page.entries);
    entries.map(|entry| entry.at).collect()
}

/// Every page of `ask`, each asked for with the `next` of the one before it, and how many entries each holds.
fn pages(
    ask: &HistoryAsk,
    mut read: impl FnMut(&HistoryAsk) -> HistoryPage,
) -> (Vec<HistoryAt>, Vec<usize>) {
    let mut pages = vec![read(ask)];
    while let Some(next) = pages.last().and_then(|page| page.next) {
        let after = Some(next);
        pages.push(read(&HistoryAsk {
            after,
            ..ask.clone()
        }));
    }
    (
        ats(&pages),
        pages.iter().map(|page| page.entries.len()).collect(),
    )
}

fn counted(ask: HistoryAsk, count: u32) -> HistoryAsk {
    let count = Some(count);
    HistoryAsk { count, ..ask }
}

/// Runs of one moment on two machines, three of them where Bea is no member: whole pages in one order, the filters
/// before the limit, and no trace of what a caller is not shown.
#[test]
fn measured_log_pages() {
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
    let key = Some(b"run-7".to_vec());
    let keyed = (rig.asked("under her key", node, a), b"run-7".to_vec());
    let hers: OrderOutcome = rig
        .home
        .done_by(Some(bea.key), verbs::ORDER_PLACE, &keyed, a);
    let plain = rig.asked("with no key", home, a);
    let _: OrderOutcome = rig
        .home
        .done_by(Some(bea.key), verbs::ORDER_PLACE, &plain, a);
    rig.place();
    rig.serve();

    let (all, sizes) = pages(&merged(), |ask| rig.history(ask));
    assert_eq!(sizes, [30, 6], "thirty merged by default");
    assert!(all.is_sorted_by_key(|at| (
        Reverse(at.at),
        at.machine,
        at.order,
        at.attempt,
        at.event
    )));
    let small = pages(&counted(merged(), 7), |ask| rig.history(ask));
    assert_eq!(small, (all.clone(), vec![7, 7, 7, 7, 7, 1]));
    let local = HistoryAsk::default();
    let (at_home, sizes) = pages(&local, |ask| rig.history(ask));
    assert_eq!(sizes, [20, 5], "twenty local by default");
    assert!(at_home.iter().all(|at| at.machine == Some(home)));
    let on_node = rig.node.as_this_machine(HISTORY, &local, world());
    let on_node: HistoryPage = decode(&done(on_node, &HISTORY).0);
    let machines = on_node.entries.iter().map(|entry| entry.at.machine);
    assert_eq!(machines.collect::<Vec<_>>(), [Some(node); 11]);

    // Bea's pages are as full as if the others' runs were not there, and a cursor laid on one of those tells nothing.
    let (shown, sizes) = pages(&merged(), |ask| rig.history_of(&bea, ask, a));
    assert_eq!(sizes, [30, 3]);
    let hidden = all.iter().position(|at| !shown.contains(at)).unwrap();
    let before = all[..hidden].last().copied();
    let [laid, own] = [Some(all[hidden]), before].map(|after| {
        let ask = HistoryAsk { after, ..merged() };
        let page = rig.history_of(&bea, &counted(ask, 2), a);
        (ats(&[page]), after.is_some())
    });
    assert_eq!(laid.0, own.0);
    let his = rig.history_of(&cid, &merged(), b);
    let sources = his.sources.iter().map(|one| one.machine);
    assert_eq!(
        (his.entries.len(), sources.collect::<Vec<_>>()),
        (3, vec![home])
    );

    let who = Some(bea.person.0);
    let by_her = HistoryAsk { who, ..merged() };
    assert_eq!(pages(&counted(by_her, 1), |ask| rig.history(ask)).1, [1, 1]);
    let by_key = HistoryAsk { key, ..merged() };
    let of_her_key = HistoryAsk {
        who,
        ..by_key.clone()
    };
    for found in [
        rig.history_of(&bea, &by_key, a),
        rig.home.owner(HISTORY, &of_her_key, a),
    ] {
        assert_eq!(
            (found.key, found.entries[0].at.order),
            (Some(KeySeen::Found), hers.order)
        );
        assert_eq!(found.entries.len(), 1);
    }
    for absent in [
        rig.home.owner(HISTORY, &by_key, a),
        rig.history_of(&cid, &by_key, b),
    ] {
        assert_eq!(
            (absent.key, absent.entries.len()),
            (Some(KeySeen::Absent), 0)
        );
    }
    let none = refused(rig.home.owner_answer(HISTORY, &counted(merged(), 0), a));
    assert_eq!(none.word, words::INPUT_UNREADABLE);
    let whole = pages(&counted(merged(), 257), |ask| rig.history(ask));
    assert_eq!(whole, (all, vec![36]), "a page is as long as it is asked");
}

/// One order that waits, runs, fails, is tried again and succeeds: each run with its own wait, start, end, pins and
/// receipts, and the highest of all its reports, though the last came home after its end.
#[test]
fn a_run_is_told_with_all_that_is_kept_of_it() {
    let mut rig = Rig::open();
    let (a, node) = (facet("a"), rig.node_id);
    rig.home.put_setting(waits::AFTER_MS, Value::Int(60_000));
    let asked = rig.asked("train", node, a);
    let placed = rig.home.owner_answer(verbs::ORDER_PLACE, &asked, a);
    let (answer, ordered) = done(placed, &verbs::ORDER_PLACE);
    let order = decode::<OrderOutcome>(&answer).order;
    rig.place();
    rig.later(60_000);
    rig.place();
    rig.serve();
    rig.place();
    rig.serve();

    let (key, from) = (rig.key(order, 1), rig.node.now());
    rig.later(25_000);
    let first = peaks(900, Some(250_000), Some(61));
    let of = |key| sampled(key, first, 6, from, from + 25_000);
    rig.report(&[key], vec![of(key), of(id("no attempt"))]);
    rig.later(25_000);
    let second = peaks(700, Some(300_000), None);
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
    rig.later(5_000);
    let last = sampled(key, peaks(950, None, None), 1, from + 55_000, from + 55_000);
    rig.report(&[], vec![last]);
    rig.serve();
    let waiting = rig.run(order, 1);
    assert!(waiting.retry.not_before.is_some() && waiting.retry.next.is_none());

    rig.later(31_000);
    rig.report(&[], Vec::new());
    rig.publish();
    rig.place();
    rig.serve();
    let again = rig.key(order, 2);
    rig.scope.end(node, again, words::EXITED, Some(0), 7_000);
    rig.serve();
    rig.place();
    let (one, two) = (rig.run(order, 1), rig.run(order, 2));
    assert_eq!(one.end, Some(end(words::EXITED, Some(3), 100_000)));
    assert_eq!(two.end, Some(end(words::EXITED, Some(0), 7_000)));
    assert_eq!(
        (one.state, one.retry.next, two.retry.next),
        (Some(OrderState::Done), Some(2), None)
    );
    assert_eq!(one.ordered_at, ordered.at);
    assert!(one.placed_at > Some(one.ordered_at) && one.started_at >= one.placed_at);
    let own = one.waits.iter().filter(|wait| !wait.queue).count();
    assert_eq!((own, two.waits.len()), (1, 0));
    let pin = Some(pins::digest(&pin("train")));
    assert_eq!((one.pins.workload, one.pins.pin), (asked.workload, pin));
    assert_eq!(one.receipts.ordered, ordered.id.0);
    assert!(one.receipts.placed.is_some() && one.receipts.placed != two.receipts.placed);
    // Twelve looks of five seconds each stand for sixty of the run's hundred.
    let measured = Measured {
        peaks: peaks(950, Some(300_000), Some(61)),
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
    let named = id("no attempt").to_stored();
    assert!(
        rows(&mut rig)
            .iter()
            .all(|(key, row)| !holds(&key.key, &named) && !holds(&row.body, &named))
    );
}

/// A machine that is not heard, a key that names nothing and a row that is gone are three different answers.
#[test]
fn a_late_an_absent_and_a_lost_part_differ() {
    let mut rig = Rig::open();
    let (a, home, node) = (facet("a"), rig.home_id, rig.node_id);
    rig.serve();
    let keyed = (rig.asked("done", node, a), b"run-1".to_vec());
    let OrderOutcome { order, .. } = rig.home.owner(verbs::ORDER_PLACE, &keyed, a);
    rig.place();
    rig.serve();
    let key = rig.key(order, 1);
    rig.scope.end(node, key, words::EXITED, Some(0), 5_000);
    rig.serve();
    rig.place();
    let key = Some(keyed.1);
    let by_key = HistoryAsk { key, ..merged() };
    let state = |page: &HistoryPage, machine: Id| {
        let source = page.sources.iter().find(|one| one.machine == machine);
        source.unwrap().state
    };
    // No verb loses a row: the body is handed the rows without one table.
    let owner = rig.home.owner_person();
    let (kept, now) = (rows(&mut rig), rig.home.now());
    for (lost, found, record) in [
        (None, KeySeen::Found, Some(RunRecord::Kept)),
        (Some(kinds::ATTEMPT), KeySeen::Found, Some(RunRecord::Lost)),
        (
            Some(kinds::PLACEMENT),
            KeySeen::Found,
            Some(RunRecord::Lost),
        ),
        (Some(kinds::ORDER), KeySeen::Lost, None),
    ] {
        let left = kept
            .iter()
            .filter(|(key, _)| Some(&key.table) != lost.as_ref());
        let mut left = Rows::new(left.cloned());
        (left.at, left.known) = (now, Some((home, owner.0)));
        let page = left
            .call(Holder::person(owner), a, HISTORY, &by_key)
            .unwrap();
        let page: HistoryPage = decode(&page.output);
        let told = page.entries.iter().map(|entry| match &entry.what {
            HistoryWhat::Run(run) => run.record,
            note => panic!("there is no note: {note:?}"),
        });
        assert_eq!((page.key, told.last()), (Some(found), record));
        if record == Some(RunRecord::Lost) {
            let states = (state(&page, node), state(&page, home));
            assert_eq!(states, (SourceState::Lost, SourceState::Whole));
        }
    }

    let late = rig.order("late", node, a);
    rig.place();
    rig.later(7_200_001);
    let page = rig.history(&merged());
    assert_eq!(
        (state(&page, node), state(&page, home)),
        (SourceState::Partial, SourceState::Whole)
    );
    assert_eq!(rig.run(late, 1).record, RunRecord::Awaited);
    rig.home.erase(&RowKey::by_id(kinds::ORDER, order), a);
    let erased: HistoryPage = rig.home.owner(HISTORY, &by_key, a);
    assert_eq!(
        (erased.key, erased.entries.len()),
        (Some(KeySeen::Absent), 0)
    );
}
