//! The clock of a house (`host clock`) at a door that is slow or silent once a wake is taken: slowness stops no turn
//! and loses no wake, silence stops a turn one lease after the last moment that its wake stood, and a wake that ended
//! is over as soon as that is heard.

use proofs_host::between::Between;
use proofs_host::native::{Clock, House};
use proofs_host::program::{now_ms, wait_for};
use serde_json::{Value, json};
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

const READ: &str = "talk.wake.read";
const TAKE: &str = "talk.wake.take";
/// How long a turn outlives the last moment that its wake stood. All times here are in milliseconds.
const LEASE: u64 = 10_000;
/// How long a slow door takes for an answer.
const SLOW: u64 = 3_000;

fn rests(ms: u64) {
    sleep(Duration::from_millis(ms));
}

fn waits_while(flag: &AtomicBool) {
    while flag.load(SeqCst) {
        rests(10);
    }
}

/// A house whose lead may be woken, with what its harness does next.
fn house(mode: &str) -> House {
    let h = House::new();
    h.limits(1, 10, 60);
    h.control("resumed");
    plans(&h, mode);
    h
}

fn plans(h: &House, mode: &str) {
    h.plan(mode, |nonce| format!("said {nonce}"));
}

/// The clock at the door `between`, run by this crate's own program: cargo builds that one for these tests, so it is
/// the clock of this tree. The `oneiron` that serves the vault is of another crate and may be older.
fn starts(h: &House, between: &Between) -> Clock {
    let program = env!("CARGO_BIN_EXE_host-node");
    Clock::started_by(program, h, &h.clocked_at(&between.door))
}

fn ms(row: &Value, key: &str) -> u64 {
    row[key].as_u64().expect("a time")
}

/// Every look at a taken wake is answered after three seconds. Its turn starts, runs on for longer than a lease and
/// ends as it would at a quick door: one take, one start, one end.
#[test]
fn a_door_that_answers_after_three_seconds_stops_no_turn() {
    let h = house("hold");
    let taken = AtomicBool::new(false);
    let between = Between::new(&h.vault.seats, move |call| {
        match call["verb"].as_str() {
            Some(TAKE) => taken.store(true, SeqCst),
            Some(READ) if taken.load(SeqCst) => rests(SLOW),
            _ => {}
        }
        None
    });
    h.timer(1, &[]);
    let clock = starts(&h, &between);
    wait_for("the harness", || h.trace("start").pop());
    rests(LEASE + 1_000);
    fs::write(h.file("finish"), "").unwrap();
    let end = h.taken_end(1);
    assert_eq!(
        (&end["outcome"], &end["code"]),
        (&json!("complete"), &json!(0))
    );
    clock.stop("-TERM");
    let mut attempt = h.journal();
    attempt.retain(|row| row["session"] == end["session"]);
    let kinds: Vec<_> = attempt.iter().map(|row| &row["kind"]).collect();
    assert_eq!(kinds, ["intent", "won", "start", "end"]);
    assert_eq!((h.events("won").len(), h.trace("start").len()), (1, 1));
    assert_eq!(h.wake()["takes"], 1);
}

/// The door falls silent while a turn runs. Its answer to the first look comes six seconds late and counts from when
/// the door read it; the one to the second look comes too late. So the turn is told to end one lease after the last
/// moment that its wake stood, and not before, and the late answer grants nothing. No look is asked on top of another.
#[test]
fn a_silent_door_stops_the_turn_at_the_end_of_its_lease() {
    let h = house("tree");
    let silent = Arc::new(AtomicBool::new(false));
    // When the door had read each look, and whether it was silent by then.
    let looks = Arc::new(Mutex::new(Vec::new()));
    let between = Between::new(&h.vault.seats, {
        let (silent, looks) = (silent.clone(), looks.clone());
        move |call| {
            if call["verb"] == READ {
                let nth = {
                    let mut looks = looks.lock().unwrap();
                    looks.push((now_ms(), silent.load(SeqCst)));
                    looks.iter().filter(|(_, silent)| *silent).count()
                };
                match nth {
                    0 => {}
                    1 => rests(2 * SLOW),
                    _ => waits_while(&silent),
                }
            }
            None
        }
    });
    h.timer(1, &[]);
    let clock = starts(&h, &between);
    wait_for("the tree", || h.trace("detached").pop());
    silent.store(true, SeqCst);
    let term = wait_for("TERM", || h.trace("term").into_iter().next());
    let looks = looks.lock().unwrap().clone();
    silent.store(false, SeqCst);
    let (heard, waited): (Vec<_>, Vec<_>) = looks.into_iter().partition(|(_, silent)| !silent);
    assert!(waited.len() <= 2, "one look at a time: {waited:?}");
    // The harness dates what it is told by the clock that only goes on, and the start has its moment by both.
    let start = h.events("start").pop().unwrap();
    let term = ms(&term, "at") + ms(&start, "wall_ms") - ms(&start, "elapsed_ms");
    // The first look of the silence was asked after the last answer before it was heard.
    let (before, first) = (heard.last().unwrap().0, waited[0].0);
    assert!(
        before + LEASE <= term,
        "{} ms too soon",
        before + LEASE - term
    );
    assert!(term < first + LEASE + 4_000, "{} ms after it", term - first);
    let end = h.taken_end(1);
    assert_eq!(
        (&end["outcome"], &end["turn"]),
        (&json!("silent"), &Value::Null)
    );
    let since = end["since_last_word_ms"].as_u64();
    assert!(since.is_some_and(|since| since >= LEASE), "{end}");
    clock.stop("-TERM");
    assert_eq!((h.events("start").len(), h.trace("start").len()), (1, 1));
}

/// The first look at a taken wake is answered late, by three seconds and then by more than a lease. The wake waits for
/// a word that still permits something, and its turn starts. A pause that is heard in that wait ends it at once, and
/// nothing starts.
#[test]
fn a_taken_wake_waits_to_hear_before_it_is_lost() {
    let h = house("normal");
    // How late the first look after a take is answered, and whether the take's own answer is kept back.
    let (late, kept) = (
        Arc::new(AtomicU64::new(0)),
        Arc::new(AtomicBool::new(false)),
    );
    let between = Between::new(&h.vault.seats, {
        let (late, kept, taken) = (late.clone(), kept.clone(), AtomicBool::new(false));
        move |call| {
            match call["verb"].as_str() {
                Some(TAKE) => {
                    taken.store(true, SeqCst);
                    waits_while(&kept);
                }
                Some(READ) if taken.swap(false, SeqCst) => rests(late.load(SeqCst)),
                _ => {}
            }
            None
        }
    });
    let clock = starts(&h, &between);
    for (n, waits) in [(1, SLOW), (2, LEASE + 1_000)] {
        late.store(waits, SeqCst);
        plans(&h, "normal");
        h.timer(1, &[]);
        let end = h.taken_end(n);
        assert_eq!(end["outcome"], "complete", "{waits} ms");
        let [intent, start] = ["intent", "start"].map(|kind| {
            let mut rows = h.events(kind);
            rows.retain(|row| row["session"] == end["session"]);
            ms(&rows[0], "elapsed_ms")
        });
        assert!(
            start - intent >= waits,
            "released after {} ms",
            start - intent
        );
        assert_eq!((h.events("start").len(), h.trace("start").len()), (n, n));
    }
    late.store(SLOW, SeqCst);
    kept.store(true, SeqCst);
    h.timer(1, &[]);
    wait_for("the take", || (h.wake()["takes"] == 3).then_some(()));
    h.control("paused");
    kept.store(false, SeqCst);
    let paused = Instant::now();
    assert_eq!(h.taken_end(3)["outcome"], "stopped-before-run");
    assert!(paused.elapsed() < Duration::from_millis(LEASE));
    clock.stop("-TERM");
    assert_eq!((h.events("start").len(), h.trace("start").len()), (2, 2));
}
