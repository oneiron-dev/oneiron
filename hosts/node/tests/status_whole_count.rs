//! The whole count at the door (`whole_count`, `host_node::door`): asked for by its name and never by a `status`, told
//! with its digests on the Owner's side alone, at one commit while the vault goes on; and, run by hand, the bar on what
//! other lines wait meanwhile ([`the_bar_while_a_million_rows_are_counted`]).

use host_node::door;
use proofs_host::program::{Home, program_is, shown, text, wait_for};
use proofs_host::{Build, Vault, log_place};
use serde_json::{Value, json};
use std::sync::Barrier;
use std::time::{Duration, Instant};

fn home() -> Home {
    program_is(env!("CARGO_BIN_EXE_host-node"));
    Home::with(&[])
}

fn whole_count(door: &std::path::Path) -> Value {
    let mut answer = door::ask(door, "whole_count", &json!({})).expect("the door answers");
    assert_eq!(answer["result"]["whole"], true, "{}", shown(&answer));
    answer["result"].take()
}

fn tables(counted: &Value) -> &[Value] {
    counted["tables"].as_array().expect("its tables")
}

fn rows(counted: &Value) -> u64 {
    tables(counted)
        .iter()
        .map(|table| table["rows"].as_u64().unwrap())
        .sum()
}

fn records(counted: &Value) -> u64 {
    let mut records = tables(counted).iter();
    let records = records.find(|table| table["table"] == "memory.record");
    records.map_or(0, |table| table["rows"].as_u64().expect("a number"))
}

fn put_record(home: &Home, n: usize) {
    let record = json!({
        "kind": "memory.record", "text": format!("record {n}"), "fields": {},
        "source": "UserStated", "level": 0, "written_from": [], "origin": n.to_be_bytes(),
    });
    home.owner("memory.put_record", record);
}

#[test]
fn a_plain_status_tells_the_same_fields_and_reads_no_more_rows() {
    let home = home();
    let rows_read = || home.ask("rows_read", json!({}))["result"]["rows_read"].as_u64();
    let read_by_one = || {
        let before = rows_read().expect("a number");
        let status = home.ask("status", json!({}))["result"].take();
        let after = rows_read().expect("a number");
        let mut fields: Vec<_> = status
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort();
        assert_eq!(
            fields.join(" "),
            "commit first_person heap held_by_holder joined journal_by_kind machine mcp_http_door \
             packs_changed rooted vault ws_door"
        );
        after - before
    };
    for params in [json!({}), json!({"whole_count": true}), json!({})] {
        let status = home.ask("status", params);
        assert!(status["result"]["tables"].is_null(), "{status}");
    }
    let before = read_by_one();
    (0..20).for_each(|n| put_record(&home, n));
    let counted = whole_count(&home.door);
    let walks = wait_for("the line of the walk", || {
        Some(home.said_lines("host.whole_count:")).filter(|walks| !walks.is_empty())
    });
    let [walk] = walks.as_slice() else {
        panic!("one walk: {walks:?}")
    };
    let said = format!(
        "host.whole_count: commit={} tables={} not_counted=0 rows={} ms=",
        counted["commit"],
        tables(&counted).len(),
        rows(&counted)
    );
    assert!(
        walk.strip_prefix(&said)
            .is_some_and(|ms| ms.parse::<u64>().is_ok()),
        "{walk}"
    );
    assert_eq!(
        read_by_one(),
        before,
        "over more rows, behind a whole count"
    );
}

#[test]
fn the_digest_is_told_on_the_owners_side_only() {
    let home = home();
    put_record(&home, 1);
    let (owners, seats) = wait_for("both sides at one commit", || {
        let [owners, seats] = [&home.door, &home.seats].map(|door| whole_count(door));
        (owners["commit"] == seats["commit"]).then_some((owners, seats))
    });
    let seats_answer = seats.to_string();
    let mut without = owners.clone();
    for table in without["tables"].as_array_mut().expect("its tables") {
        let digest = table.as_object_mut().expect("fields").remove("digest");
        let digest = digest.expect("a digest of each table");
        assert_eq!(text(&digest).len(), 64);
        assert!(!seats_answer.contains(text(&digest)));
    }
    assert!(records(&seats) == 1 && !seats_answer.contains("digest"));
    assert_eq!(
        seats["tables"], without["tables"],
        "the counts are the same"
    );
}

// Concurrent writes must report a stale commit. Only one count can be in flight.
#[test]
fn a_commit_that_came_in_while_the_rows_were_counted_is_told_and_not_counted() {
    const ROUNDS: usize = 6;
    const BATCH: usize = 10;
    const PUTS: usize = ROUNDS * BATCH;
    let home = home();
    // Give even the first walk rows to digest, with origins distinct from the concurrent puts.
    (PUTS..2 * PUTS).for_each(|n| put_record(&home, n));
    let before = whole_count(&home.door);
    let mut answers = Vec::new();
    for round in 0..ROUNDS {
        let start = Barrier::new(3);
        let ask = || {
            start.wait();
            (0..BATCH)
                .map(|_| home.ask("whole_count", json!({})))
                .collect::<Vec<_>>()
        };
        std::thread::scope(|scope| {
            scope.spawn(|| {
                start.wait();
                for n in 0..BATCH {
                    put_record(&home, round * BATCH + n);
                }
            });
            let another = scope.spawn(ask);
            answers.extend(ask());
            answers.extend(another.join().expect("another asker"));
        });
    }
    let mut successful = Vec::new();
    let mut busy = 0;
    let mut overlapped = false;
    for answer in answers {
        if !answer["error"].is_null() {
            assert_eq!(
                answer["error"]["data"]["word"], "host.whole_count_running",
                "{answer}"
            );
            busy += 1;
            continue;
        }
        let count = &answer["result"];
        assert_eq!(count["whole"], true);
        let commit = count["commit"].as_u64().unwrap();
        let end = count["commit_at_end"].as_u64().unwrap();
        assert!(end >= commit);
        overlapped |= end > commit;
        successful.push((commit, records(count)));
    }
    assert!(
        busy > 0 && overlapped,
        "busy: {busy}, counts: {successful:?}"
    );
    successful.sort_by_key(|&(commit, _)| commit);
    assert!(
        successful.windows(2).all(|rows| {
            let ((a, n), (b, m)) = (rows[0], rows[1]);
            n <= m && (a != b || n == m)
        }),
        "{successful:?}"
    );
    assert_eq!(
        records(&whole_count(&home.door)),
        records(&before) + PUTS as u64
    );
}

#[test]
fn two_machines_of_one_vault_tell_the_same_of_every_table_that_travels() {
    let mut first = Vault::open(Build::default());
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    for text in ["one thing to keep", "and another"] {
        first.keep_record(text, log_place());
    }
    first.exchange_with(&mut second);
    let [first, second] = [&mut first, &mut second].map(|vault| {
        let counted = vault.host().gate().store_snapshot().whole_count(&|| true);
        let mut tables = counted.expect("nobody stops the walk").tables;
        tables.retain(|_, count| count.as_ref().is_ok_and(|count| count.stay == 0));
        tables
    });
    assert!(first.keys().any(|table| table.as_str() == "memory.record"));
    assert_eq!(first, second);
}

// Counting a million rows must add under 100 ms to a request. Run in release mode.
///
/// ```text
/// cargo test --release --locked --offline -p workspace-hack -p host-node --test status_whole_count -- \
///     --ignored --nocapture the_bar_while_a_million_rows_are_counted
/// ```
#[test]
#[ignore = "it fills a vault with a million rows: run by hand, in a release build"]
fn the_bar_while_a_million_rows_are_counted() {
    const ROWS: u64 = 1_000_000;
    const LONGER: Duration = Duration::from_millis(100);
    const TURNS: usize = 5_000;
    let mut home = home();
    let (mut turns, mut size) = (0, 0);
    let began = Instant::now();
    while size < ROWS {
        home.put_long_turns(turns..turns + TURNS);
        turns += TURNS;
        size = rows(&whole_count(&home.door));
    }
    println!(
        "{size} rows: {turns} long turns, put in {:?}",
        began.elapsed()
    );
    home.restart();

    let put = std::cell::Cell::new(turns);
    let search = json!({
        "words": "raft log compaction and quorum leases", "vector": null,
        "tables": ["memory.record"], "limit": 10,
    });
    let lines: [(&str, &dyn Fn()); 3] = [
        ("status", &|| drop(home.ask("status", json!({})))),
        ("memory.search", &|| {
            drop(home.owner("memory.search", search.clone()))
        }),
        ("memory.put_record", &|| {
            put_record(&home, put.replace(put.get() + 1))
        }),
    ];
    let one_of_each = |waits: &mut [Vec<Duration>; 3]| {
        for ((_, line), waits) in lines.iter().zip(waits) {
            let asked = Instant::now();
            line();
            waits.push(asked.elapsed());
        }
    };
    let beside_a_count = |line: &mut dyn FnMut()| {
        std::thread::scope(|scope| {
            let door = &home.door;
            let count = scope.spawn(move || whole_count(door));
            while !count.is_finished() {
                line();
            }
            count.join().expect("the count");
        });
    };
    let (mut without, mut with) = ([vec![], vec![], vec![]], [vec![], vec![], vec![]]);
    // Match the sample sizes to include ordinary disk-sync stalls in both runs.
    (0..25).for_each(|_| one_of_each(&mut without));
    for _ in 0..4 {
        beside_a_count(&mut || one_of_each(&mut with));
        while without[0].len() < with[0].len() {
            one_of_each(&mut without);
        }
    }
    let resident = || {
        let parts = home.ask("memory_by_part", json!({}))["result"].take();
        parts["resident"].as_u64().expect("a number")
    };
    let (before, mut most) = (resident(), 0);
    beside_a_count(&mut || most = most.max(resident()));
    println!("the host holds {before} bytes before a count, {most} at the most beside it");
    (0..3).for_each(|_| drop(whole_count(&home.door)));
    println!("eight walks, the last three with no other line beside them:");
    home.said_lines("host.whole_count:")
        .iter()
        .for_each(|walk| println!("{walk}"));

    let mut missed = vec![];
    for (((line, _), without), with) in lines.iter().zip(&mut without).zip(&mut with) {
        let [(half, worst), (half_with, worst_with)] = [&mut *without, &mut *with].map(|waits| {
            waits.sort();
            (waits[waits.len() / 2], waits[waits.len() - 1])
        });
        println!(
            "{line}: median {half:?}, worst {worst:?} of {}; beside a count {half_with:?}, {worst_with:?} of {}",
            without.len(),
            with.len()
        );
        if half_with > half + LONGER || worst_with > worst + LONGER {
            missed.push(line);
        }
    }
    assert!(missed.is_empty(), "past the bar: {missed:?}");
}
