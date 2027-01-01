#![cfg(target_os = "linux")]

use crate::native_builder_program::{CLOSES, serves};
use core_gate::words::CALL_ID_REUSED;

use host_node::door;

use proofs_host::between::Between;
use proofs_host::program::{text, wait_for, with, word};
use proofs_host::seats::native_seat::{AFTER, BEFORE, NativeSeat, Turn};
use serde_json::{Value, json};

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, mpsc};

const ASK: &str = "model.attempt.free.unkept";

const HEARD: &str = "finish('heard');";

const RAN: &str = "OBSERVED: the program finished (calls: 0) and answers: \"heard\"";

const BOUND: usize = 64;

fn builds() -> String {
    let edit = json!({"before": BEFORE, "after": AFTER});
    format!(
        "await program.builder.claim(null);
        await program.builder.plan({{ text: 'Change the one word the check looks for.' }});
        await program.builder.edit({edit});
        await program.builder.check(null);"
    )
}

fn run(seat: NativeSeat, between: &Between) -> Turn {
    let mut turn = seat.begins_at(&between.door);
    turn.asked();
    turn.says(HEARD);
    turn
}

fn survives_loss(count: usize) {
    let seat = NativeSeat::by_programs(serves, &[]);
    let seen = Arc::new(Mutex::new(vec![]));
    let replies = seen.clone();
    let between = Between::losing(&seat.home.seats, move |call, answer| {
        let native = &answer["result"]["native"];
        if call["verb"] != ASK || !native["made"].is_object() {
            return false;
        }
        let mut replies = replies.lock().unwrap();
        replies.push(native.clone());
        replies.len() <= count
    });
    let mut turn = run(seat, &between);
    let ask = turn.asked();
    assert_eq!(ask.told.matches(RAN).count(), 1, "{}", ask.told);
    let receipts = turn.seat.home.receipts();
    let done = |verb: &str| {
        let of_it = |receipt: &&Value| receipt["verb"] == verb && receipt["end"] == "Applied";
        receipts.iter().filter(of_it).count()
    };
    assert_eq!([ASK, "codemode.execute"].map(done), [1, 1]);
    turn.says(&builds());
    turn.asked();
    turn.says(CLOSES);
    turn.ends();
    let replies = seen.lock().unwrap();
    let first = &replies[0];
    assert_eq!(first["made"]["end"], "Applied");
    assert!(!text(&first["output_raw"]).is_empty());
    assert!(
        replies[1..=count].iter().all(|retry| retry == first),
        "{replies:?}"
    );
}

fn again(call: &Value, more: Value) -> Value {
    let [verb, place, args, name] = ["verb", "place", "args_raw", "call"].map(|part| &call[part]);
    let same = json!({"verb": verb, "place": place, "args_raw": args, "call": name});
    with(&same, more)
}

#[test]
fn losing_one_reply_of_a_look_and_the_native_turn() {
    survives_loss(1);
}

#[test]
fn losing_three_replies_of_looks_in_a_row_and_the_native_turn() {
    survives_loss(3);
}

#[test]
fn losing_the_ticks_run_before_the_look_and_the_native_turn() {
    let seat = NativeSeat::by_programs(serves, &[]);
    let (landed, lands) = mpsc::channel::<()>();
    let (lands, first) = (Mutex::new(lands), AtomicBool::new(true));
    let between = Between::new(&seat.home.seats, move |call| {
        if call["verb"] == ASK && first.swap(false, SeqCst) {
            let _ = lands.lock().expect("the run's landing").recv();
        }
        None
    });
    let mut turn = run(seat, &between);
    wait_for("the tick's run of the ask", || {
        let made = |receipt: &Value| receipt["verb"] == ASK && receipt["end"] == "Applied";
        turn.seat.home.receipts().iter().any(made).then_some(())
    });
    landed.send(()).expect("the first telling waits");
    let ask = turn.asked();
    assert!(ask.told.contains(RAN), "{}", ask.told);
}

#[test]
fn after_the_takers_word_the_host_keeps_no_entry_for_the_call() {
    let seat = NativeSeat::by_programs(serves, &[]);

    let (sender, tellings) = mpsc::channel();
    let between = Between::losing(&seat.home.seats, move |call, answer| {
        if call["verb"] == ASK {
            let _ = sender.send((call.clone(), answer["result"].clone()));
        }
        false
    });
    let mut turn = run(seat, &between);
    turn.asked();
    let mut heard = vec![];
    let (word, answered) = wait_for("the taker's word", || {
        for (call, result) in tellings.try_iter() {
            if call["taken"] == true {
                return Some((call, result));
            }
            heard.push((call, result));
        }
        None
    });
    let is_a_look = |(call, _): &&(Value, Value)| call["call"] == word["call"] && *call != word;
    let (look, handed) = heard.iter().rfind(is_a_look).expect("a look");
    assert!(handed["native"]["made"].is_object(), "{handed}");
    let marked = json!({"taken": true, "as": word["as"]});
    assert_eq!(word, with(look, marked));
    assert_eq!(word["as"]["key"], look["as"]["key"]);
    let (home, taker) = (&turn.seat.home, &turn.seat.resident);
    let later = home.tell_as(taker, again(look, json!({})))["result"].take();
    for told in [answered, later] {
        assert_eq!(told["answer"], "done", "{told}");
        assert_eq!(told["native"], Value::Null, "{told}");
    }
}

#[test]
fn a_lost_word_leaves_the_turn_whole_and_its_entry_goes_first_from_the_bound() {
    let seat = NativeSeat::by_programs_asking(serves, 2 * BOUND as u64);
    let (frees, way) = mpsc::channel::<()>();
    let way = Mutex::new(way);
    let between = Between::stopping(&seat.home.seats, move |call| {
        let word = call["taken"] == true;
        if word {
            let _ = way.lock().expect("the way of the word").recv();
        }
        word
    });
    let mut turn = seat.begins_at(&between.door);
    turn.asked();
    turn.says(&builds());
    turn.asked();
    let word = wait_for("the taker's word", || {
        let asked = between.asked().into_iter();
        let mut calls = asked.map(|mut request| request["params"].take());
        calls.find(|call| call["taken"] == true)
    });
    let (home, taker) = (&turn.seat.home, &turn.seat.resident);
    let told = |more: Value| home.tell_as(taker, again(&word, more))["result"].take();
    assert_eq!(told(json!({"taken": "yes"})), Value::Null);
    assert!(told(json!({}))["native"]["made"].is_object());

    let names: Vec<String> = (1..BOUND).map(|n| format!("one more ask {n}")).collect();
    for name in &names {
        assert_eq!(told(json!({"call": name}))["answer"], "held");
    }
    let in_flight = |name: &String| told(json!({"call": name}))["native"]["fill"].is_string();
    wait_for("each ask behind it to be in flight", || {
        names.iter().all(in_flight).then_some(())
    });
    assert_eq!(told(json!({}))["native"], Value::Null);
    turn.says(CLOSES);
    turn.ends();
    drop(frees);
}

#[test]
fn another_key_telling_the_same_call_is_refused_and_its_word_lets_nothing_go() {
    let seat = NativeSeat::by_programs(serves, &[]);
    let (seats, other) = (seat.home.seats.clone(), seat.home.seat("another"));

    let refused = Arc::new(Mutex::new(vec![]));
    let between = Between::losing(&seat.home.seats, {
        let refused = refused.clone();
        move |call, answer| {
            let made = &answer["result"]["native"]["made"];
            let mut refused = refused.lock().expect("what the other key is told");
            if call["verb"] != ASK || !made.is_object() || !refused.is_empty() {
                return false;
            }
            for more in [json!({}), json!({"taken": true})] {
                let told = door::call_as(&seats, &other.key(), &again(call, more).to_string());
                refused.push(told.expect("the door answers").0);
            }
            true
        }
    });
    let mut turn = run(seat, &between);
    let ask = turn.asked();
    let refused = refused.lock().expect("what the other key is told");
    let words: Vec<&str> = refused.iter().map(word).collect();
    assert_eq!(words, [CALL_ID_REUSED.as_str(); 2]);
    assert_eq!(ask.told.matches(RAN).count(), 1, "{}", ask.told);
}
