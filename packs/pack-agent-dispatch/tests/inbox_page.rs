//! Row the-inbox-page-reads-one-agents-wakes-by-an-index: a page of `dispatch.inbox` costs what it shows, not the
//! history of its place. Alone in its program, so that the rows the Store hands out meanwhile
//! (`proofs_host::rows_read`) are this test's own.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_agent_dispatch::forms::{Cause, InboxArgs, InboxMark, InboxShown, WakeArgs};
use pack_agent_dispatch::{body, declaration, kinds, verbs, wake_id};
use pack_tasks::forms::{CreateArgs, Created};
use proofs_host::models::encode;
use proofs_host::{Build, LetIn, Steered, Steps, Vault, decode, done, frame, rows_read};
use std::ops::Range;
use std::time::{Duration, Instant};

/// Both sizes in one run, by the builder's method: five pages after one warm-up, the four pages in turn, each timed
/// and counted in the rows the Store handed out, printed, then held to the bar. One vault keeps 1,000 wakes at the
/// place and the other 100,000: in each the reader has 100 of them waiting, the idle agent none and the busy agent
/// the rest. Last, with no bar: the busy agent's page once 100,000 wakes of its own are all taken and its cursor is
/// at the end. A debug build, as the done command's. Making the 101,100 wakes through the Gate alone takes longer
/// than a minute: the done command runs it by name.
#[test]
#[ignore = "longer than a minute: run by name with --ignored --exact"]
fn the_inbox_page_at_100000_wakes_costs_at_most_twice_the_page_at_1000() {
    const CAUSE: Name = Name::new("dispatch.tests.page_cost");
    let desk = Place::whole_world(Id::of(Purpose::new("dispatch.tests.page_cost"), &[b"desk"]));
    let cause = |n: u64| Cause {
        kind: CAUSE,
        row: RowKey::new(CAUSE, n.to_be_bytes()),
    };
    // The wakes of `who` for these causes, each made by the pack's own wake, a thousand to an act, on a task of its
    // own: the rows of wakes the acts wrote, and the receipt of the last act.
    let wake = |vault: &mut Vault, steps: &Steps, who: LetIn, causes: Range<u64>| {
        let line = CreateArgs::line("what the wakes stand on");
        let made: Created = vault.done_by(Some(who.key), pack_tasks::verbs::CREATE, &line, desk);
        let from = Some(RowKey::by_id(TABLE_ENTITY, made.task));
        let args = |n: u64| WakeArgs {
            agent: who.person.0,
            cause: cause(n),
            line: None,
            class: None,
            job: None,
            from: from.clone(),
            facet_id: None,
        };
        let (mut written, mut last) = (0, None);
        for lot in causes.collect::<Vec<_>>().chunks(1_000) {
            steps.joining(
                verbs::WAKE,
                lot.iter().map(|&n| frame(encode(&args(n)))).collect(),
            );
            let woken = vault.call_as(&who.key, verbs::WAKE, &args(lot[0]), desk);
            let receipt = done(woken, &verbs::WAKE).1;
            written += receipt
                .changed
                .iter()
                .filter(|key| key.table == kinds::CURSOR)
                .count();
            last = Some(receipt);
        }
        (written, last.expect("one act at least"))
    };
    // A vault whose place keeps `kept` wakes, with its reader, idle agent and busy agent.
    let vault_of = |kept: u64| {
        let steps = Steps::default();
        let build = Build::default()
            .with_pack(declaration(), Steered::new(body(), steps.clone()))
            .with_pack(pack_tasks::declaration(), pack_tasks::body());
        let mut vault = Vault::open(build.clone());
        for pack in &build.compiled {
            vault.install(pack);
        }
        vault.never_ask_for_reversible_work();
        let agents = ["reader", "idle", "busy"].map(|label| vault.let_in_agent(label, Some(desk)));
        for agent in agents {
            vault.name_agent(agent.person);
        }
        let (waiting, _) = wake(&mut vault, &steps, agents[0], 0..100);
        let (rest, _) = wake(&mut vault, &steps, agents[2], 0..kept - 100);
        assert_eq!(
            waiting + rest,
            kept as usize,
            "the place keeps {kept} wakes"
        );
        (vault, steps, agents)
    };
    // One page of `who`'s inbox from `cursor`: how long it took, the rows the Store handed out, what it showed.
    let page = |vault: &mut Vault, who: LetIn, cursor: &[InboxMark]| {
        let args = InboxArgs {
            agent: who.person.0,
            cursor: cursor.to_vec(),
            size: None,
        };
        let (rows, started) = (rows_read(), Instant::now());
        let read = vault.call_as(&who.key, verbs::INBOX, &args, desk);
        let took = started.elapsed();
        let rows = rows_read() - rows;
        let shown: InboxShown = decode(&done(read, &verbs::INBOX).0);
        (took, rows, shown)
    };
    let ms = |took: &Duration| took.as_secs_f64() * 1e3;
    let median = |taken: &[(Duration, u64)]| {
        let mut times: Vec<Duration> = taken.iter().map(|(took, _)| *took).collect();
        times.sort();
        times[times.len() / 2]
    };
    let mut sizes = [vault_of(1_000), vault_of(100_000)];

    let named = [
        "the reader's page, 100 waiting, at 1,000 wakes",
        "the reader's page, 100 waiting, at 100,000 wakes",
        "the idle agent's page, none waiting, at 1,000 wakes",
        "the idle agent's page, none waiting, at 100,000 wakes",
    ];
    let mut pages: [Vec<(Duration, u64)>; 4] = Default::default();
    for round in 0..6 {
        for (at, taken) in pages.iter_mut().enumerate() {
            let (vault, _, [reader, idle, _]) = &mut sizes[at % 2];
            let (who, waiting) = if at < 2 { (*reader, 100) } else { (*idle, 0) };
            let (took, rows, shown) = page(vault, who, &[]);
            assert_eq!(shown.wakes.len(), waiting, "{}", named[at]);
            if round > 0 {
                taken.push((took, rows));
            }
        }
    }
    for (name, taken) in named.iter().zip(&pages) {
        let times: Vec<String> = taken
            .iter()
            .map(|(took, _)| format!("{:.2} ms", ms(took)))
            .collect();
        let rows: Vec<u64> = taken.iter().map(|(_, rows)| *rows).collect();
        let median = ms(&median(taken));
        println!(
            "{name}: {} (median {median:.2} ms); rows read {rows:?}",
            times.join(", ")
        );
    }
    let (at_1000, at_100000) = (median(&pages[0]), median(&pages[1]));
    let ratio = at_100000.as_secs_f64() / at_1000.as_secs_f64();
    println!("the page at 100,000 wakes takes {ratio:.2} times the page at 1,000");
    let idle = |at: usize| {
        pages[at]
            .iter()
            .map(|(_, rows)| *rows)
            .collect::<Vec<u64>>()
    };
    let (idle_1000, idle_100000) = (idle(2), idle(3));

    // Her number at hand-in, with no bar: the busy agent's page once 100,000 wakes of its own are all taken.
    let (vault, steps, [_, _, busy]) = &mut sizes[1];
    let busy = *busy;
    let (written, last) = wake(vault, steps, busy, 99_900..100_000);
    assert_eq!(written, 100, "the busy agent has 100,000 wakes");
    // Past the last of them: the moment of the last act, and each wake it made.
    let given = (99_900..100_000).map(|n| wake_id(&busy.person.0, &cause(n)));
    let at_the_end = [InboxMark {
        machine: last.machine,
        at: last.at,
        given: given.collect(),
    }];
    let _warm_up = page(vault, busy, &at_the_end);
    let taken: Vec<(Duration, u64, InboxShown)> =
        (0..5).map(|_| page(vault, busy, &at_the_end)).collect();
    assert!(
        taken.iter().all(|(_, _, shown)| shown.wakes.is_empty()),
        "all are taken"
    );
    let times: Vec<String> = taken
        .iter()
        .map(|(took, ..)| format!("{:.2} ms", ms(took)))
        .collect();
    let rows: Vec<u64> = taken.iter().map(|(_, rows, _)| *rows).collect();
    let taken: Vec<(Duration, u64)> = taken
        .into_iter()
        .map(|(took, rows, _)| (took, rows))
        .collect();
    let median_taken = ms(&median(&taken));
    println!(
        "AT HAND-IN, an agent with 100,000 taken wakes of its own and the cursor at the end: {} \
         (median {median_taken:.2} ms); rows read {rows:?}",
        times.join(", ")
    );

    assert!(
        ratio <= 2.0,
        "the page at 100,000 wakes took {ratio:.2} times the page at 1,000: {at_100000:?} against {at_1000:?}"
    );
    assert!(
        idle_100000.iter().max() <= idle_1000.iter().min(),
        "an agent with none waiting read {idle_100000:?} rows a page at 100,000 wakes, {idle_1000:?} at 1,000"
    );
}
