use crate::recall::{BUILD, alone, ms, report, under_100_ms};
use proofs_host::long_turns::{TURNS, questions};
use proofs_host::program::{Home, wait_for};
use serde_json::json;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WARMED: &str = "host.warm_up: ";

fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

fn told(line: &str, name: &str) -> u128 {
    let told = line
        .split(' ')
        .find_map(|word| word.strip_prefix(name)?.strip_prefix('='));
    told.and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("{name} in {line}"))
}

#[test]
fn the_first_ask_of_a_home_that_has_served_a_second_answers_inside_the_bar() {
    let _serial = alone();
    let mut home = Home::with(&["recall"]);
    let filling = Instant::now();
    home.put_long_turns(0..TURNS);
    println!(
        "filled {TURNS} turns in {:.2} s",
        filling.elapsed().as_secs_f64()
    );

    home.stop();
    let opening = Instant::now();
    home.open();
    let status = home.ask("status", json!({}));
    let open_ms = ms(opening.elapsed());
    assert!(status["result"].is_object(), "{status}");
    std::thread::sleep(Duration::from_secs(1));

    let ask = |question: &str| {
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

    let rows = first["rows"].as_array().expect("recall rows");
    assert!(!rows.is_empty(), "{first}");
    println!(
        "open ({TURNS} turns, {BUILD}) {open_ms:.2} ms. Warm-up: {:?}",
        home.said_lines(WARMED)
    );
    println!(
        "first recall.ask {first_ms:.2} ms, marked {}, {} rows",
        first["mark"],
        rows.len()
    );
    report("recall.ask after warm-up", later);
    under_100_ms("first recall.ask", first_ms);
    assert!(
        cfg!(debug_assertions) || first["mark"] == "Full",
        "the first ask is marked {}: {}",
        first["mark"],
        first["why"]
    );
}

#[test]
fn the_open_does_not_wait_for_the_warm_up_and_the_door_answers_while_it_runs() {
    let _serial = alone();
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

        acts.iter()
            .any(|(sent, back)| began < *sent && *back < ended)
    });
    assert!(
        answered,
        "in no start of three did the door answer an act while the warm-up ran: the open or the \
         door waited for it"
    );
}
