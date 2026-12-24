//! The home host warms the tokenizer (row the-first-recall-ask-after-a-start-answers-under-its-deadline). Once the
//! program has opened a vault and serves its door, a thread of its own makes the table of tokens Recall counts with,
//! by one call into the pack, and says so in its run log (`host.warm_up:`). The first `recall.ask` of a process that
//! has served for a second then answers inside the bar of 100 ms, as a later one does; the open does not wait for the
//! table, and the door answers while it is made. Only a release build judges the times, as the file of the bars at
//! ten thousand turns does (`word_search_10k_latency.rs`): a debug build runs the same fill and asks, and reports.

use proofs_host::long_turns::{TURNS, questions};
use proofs_host::program::{Home, wait_for};
use serde_json::json;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The bar of an ask in a process that has answered one, in milliseconds.
const BAR_MS: f64 = 100.0;

/// What begins the program's line of its warm-up.
const WARMED: &str = "host.warm_up: ";

fn ms(took: Duration) -> f64 {
    took.as_secs_f64() * 1_000.0
}

/// Now, in milliseconds since 1970: the clock of the warm-up's line.
fn unix_ms() -> u128 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.expect("a clock past 1970").as_millis()
}

/// The number the warm-up's line says under `name`.
fn told(line: &str, name: &str) -> u128 {
    let told = line
        .split(' ')
        .find_map(|word| word.strip_prefix(name)?.strip_prefix('='));
    told.and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{name} in {line}"))
}

fn p50_p95_max(samples: &[f64]) -> (f64, f64, f64) {
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let p95 = ((0.95 * sorted.len() as f64).ceil() as usize).saturating_sub(1);
    let last = sorted.len() - 1;
    (
        sorted[sorted.len() / 2],
        sorted[p95.min(last)],
        sorted[last],
    )
}

/// MUST PROVE a, by the fill and the measure of the 10k file: in a fresh process of the program, a second after its
/// door answered, the first ask (effort `call`) answers inside the bar, and whole.
#[test]
fn the_first_ask_of_a_home_that_has_served_a_second_answers_inside_the_bar() {
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let mut home = Home::with(&["recall"]);
    let filling = Instant::now();
    home.put_long_turns(0..TURNS);
    println!(
        "filled {TURNS} turns in {:.2} s",
        filling.elapsed().as_secs_f64()
    );

    // A fresh process: its door answers, and a second later its first ask comes.
    home.stop();
    let opening = Instant::now();
    home.open();
    let status = home.ask("status", json!({}));
    let open_ms = ms(opening.elapsed());
    assert!(status["result"].is_object(), "{status}");
    std::thread::sleep(Duration::from_secs(1));

    let ask = |question: &String| {
        let asked = json!({"question": question, "kinds": [], "seeds": [], "effort": "call"});
        let started = Instant::now();
        let reply = home.owner("recall.ask", asked);
        (ms(started.elapsed()), reply)
    };
    let questions = questions();
    let (first_ms, first) = ask(&questions[0]);
    let later: Vec<f64> = questions[1..]
        .iter()
        .map(|question| ask(question).0)
        .collect();
    let (p50, p95, max) = p50_p95_max(&later);
    let rows = first["rows"].as_array().map_or(0, Vec::len);
    println!(
        "the open ({TURNS} turns, {build}): {open_ms:.2} ms from the start of the process to its \
         door's first answer"
    );
    println!("the warm-up ({build}): {:?}", home.said_lines(WARMED));
    println!(
        "recall.ask ({TURNS} turns, effort call, {build}): the first ask, a second after the door \
         answered, took {first_ms:.2} ms, marked {}, {rows} rows. The {} after it: \
         p50={p50:.2} ms, p95={p95:.2} ms, max={max:.2} ms",
        first["mark"],
        later.len()
    );
    assert!(rows > 0, "the first ask is answered with rows: {first}");
    assert!(
        cfg!(debug_assertions) || first_ms < BAR_MS,
        "the first ask took {first_ms:.2} ms: past the bar of {BAR_MS} ms"
    );
    assert!(
        cfg!(debug_assertions) || first["mark"] == "Full",
        "the first ask is marked {}: {}",
        first["mark"],
        first["why"]
    );
}

/// MUST PROVE b, by an act answered while the warm-up runs: from the door's first answer on, the Owner acts at it until
/// the program says its warm-up is over, and an act sent after the warm-up began is answered before it ended. Were the
/// warm-up made in the open, or the door to wait for it, no act would be answered before its end.
#[test]
fn the_open_does_not_wait_for_the_warm_up_and_the_door_answers_while_it_runs() {
    let mut home = Home::with(&["recall"]);
    let mut turn = 0;
    // A start in which no act happened to fall inside the warm-up proves nothing either way: what else the machine
    // does can only make the door's first answer come later. The best of three starts counts.
    let answered = (0..3).any(|start| {
        if start > 0 {
            home.restart();
        }
        let mut acts = Vec::new();
        let warmed = wait_for("the warm-up's line", || {
            let sent = unix_ms();
            home.put_long_turns(turn..turn + 1);
            acts.push((sent, unix_ms()));
            turn += 1;
            home.said_lines(WARMED).pop()
        });
        let (began, ended) = (told(&warmed, "began"), told(&warmed, "ended"));
        let inside = acts
            .iter()
            .filter(|(sent, back)| began < *sent && *back < ended)
            .count();
        println!(
            "start {start}: {warmed}; {inside} of {} acts were sent after it began and answered \
             before it ended",
            acts.len()
        );
        inside > 0
    });
    assert!(
        answered,
        "in no start of three did the door answer an act while the warm-up ran: the open or the \
         door waited for it"
    );
}
