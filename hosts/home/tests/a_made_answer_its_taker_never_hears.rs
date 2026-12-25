//! A made answer its taker never hears. A native builder asks its model, the request leaves, the model answers, and the
//! tick runs the ask's act again with that answer, which makes the answer of the ask. Its taker, the harness, takes it
//! by telling the same call again at each look. The Gate keeps the answer for that one run and never for a repeat; the
//! serving host keeps what the run made, hands it to every look of the call that asked it, and lets it go when its
//! taker says that it holds it, never because it was sent. Each test owns the order of what goes between the two, and
//! loses or puts in exactly what its name says, with no load and no wait of its own. The lines read, in order, and the
//! form of the taker's word: `a_made_answer_its_taker_never_hears.md`, beside this file.
#![cfg(target_os = "linux")]

#[path = "../src/inference.rs"]
mod inference;
#[allow(dead_code)]
#[path = "../src/native/mod.rs"]
mod native;

use core_gate::Ports;
use core_gate::words::CALL_ID_REUSED;
use host_home::linked;
use host_node::door;
use host_node::program::{Units, serve_with_units};
use proofs_host::between::Between;
use proofs_host::program::{wait_for, with, word};
use proofs_host::seats::native_seat::{AFTER, BEFORE, NativeSeat, Turn};
use serde_json::{Value, json};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, mpsc};

/// The verb of a native builder's ask of its model: its first telling, and each look at it after.
const ASK: &str = "model.attempt.free.unkept";

/// What the model answers: a program that does nothing but finish on a word.
const HEARD: &str = "finish('heard');";

/// What the next ask tells of that program, once for each time it ran.
const RAN: &str = "OBSERVED: the program finished (calls: 0) and answers: \"heard\"";

/// What the model answers to end the turn whole, once the program of [`builds`] did the work.
const CLOSES: &str = "\
    await program.builder.hand_in({ text: 'The pears are green and the check says so.' });
    await program.builder.end({ text: 'Done: the pears are green.' });";

/// The most asks that the serving host keeps.
const BOUND: usize = 64;

fn ports(ports: &mut Ports) {
    inference::configure_ports(ports);
    native::ports::configure_ports(ports);
}

/// `oneiron run`, with other units than this machine's.
fn serves(units: Units, vault: [&str; 2], flags: &[&str]) -> ExitCode {
    let quote = native::ports::quote;
    serve_with_units("oneiron", linked::linked, ports, quote, units, vault, flags)
}

/// A program that takes the task, makes its one change and starts the check of it.
fn builds() -> String {
    let edit = json!({"before": BEFORE, "after": AFTER});
    format!(
        "await program.builder.claim(null);
        await program.builder.plan({{ text: 'Change the one word the check looks for.' }});
        await program.builder.edit({edit});
        await program.builder.check(null);"
    )
}

/// The next ask tells that the program in the answer ran, once, and the vault has one done act of the ask and one run.
/// The turn goes on from there and ends whole.
fn ran_once_and_ends_whole(mut turn: Turn) {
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
}

/// This telling of an ask once more, with `more` beside it, for whoever proves it.
fn again(call: &Value, more: Value) -> Value {
    let [verb, place, args, name] = ["verb", "place", "args_raw", "call"].map(|part| &call[part]);
    let same = json!({"verb": verb, "place": place, "args_raw": args, "call": name});
    with(&same, more)
}

/// The reply of one look that the made answer is handed over in is lost after the look landed. The serving host let
/// nothing go as it sent it: the next look is handed the answer again, and the turn ends whole. The request had left:
/// the model was asked and answered, and the tick's run made the answer ("Applied") that went in the lost reply.
#[test]
fn losing_one_reply_of_a_look_and_the_native_turn() {
    let seat = NativeSeat::by_programs(serves, &[]);
    // The door's answer to the look that the answer was handed over in, which the harness never heard.
    let lost = Arc::new(Mutex::new(None));
    let between = Between::losing(&seat.home.seats, {
        let lost = lost.clone();
        move |call, answer| {
            let made = &answer["result"]["native"]["made"];
            let mut lost = lost.lock().expect("the lost reply");
            let first = call["verb"] == ASK && made.is_object() && lost.is_none();
            if first {
                *lost = Some(answer.clone());
            }
            first
        }
    });
    let mut turn = seat.begins_at(&between.door);
    turn.asked();
    turn.says(HEARD);
    ran_once_and_ends_whole(turn);
    let lost = lost.lock().expect("the lost reply").take();
    let lost = lost.expect("a reply that handed the answer over");
    let handed = &lost["result"]["native"];
    assert_eq!(handed["made"]["end"], "Applied", "{handed}");
    let output = handed["output_raw"].as_str().unwrap_or_default();
    assert!(!output.is_empty(), "{handed}");
}

/// The replies of three such looks in a row are lost. Each carried what the one that is heard carries, the same output
/// and the same receipt, and nothing ran again to make it.
#[test]
fn losing_three_replies_of_looks_in_a_row_and_the_native_turn() {
    let seat = NativeSeat::by_programs(serves, &[]);
    // What each look was handed that was told of a made answer: the first three of them are lost.
    let handed = Arc::new(Mutex::new(vec![]));
    let between = Between::losing(&seat.home.seats, {
        let handed = handed.clone();
        move |call, answer| {
            let native = &answer["result"]["native"];
            if call["verb"] != ASK || !native["made"].is_object() {
                return false;
            }
            let mut handed = handed.lock().expect("what was handed over");
            handed.push(native.clone());
            handed.len() <= 3
        }
    });
    let mut turn = seat.begins_at(&between.door);
    turn.asked();
    turn.says(HEARD);
    ran_once_and_ends_whole(turn);
    let handed = handed.lock().expect("what was handed over");
    let [first, second, third, heard, ..] = &handed[..] else {
        panic!("three lost replies and one that is heard: {handed:?}")
    };
    assert_eq!(first["made"]["end"], "Applied", "{first}");
    assert_eq!([second, third, heard], [first; 3]);
}

/// FOUND: the answer is kept. The tick's run of the ask, the Gate's one hand-over of the made answer, comes while the
/// harness has no look at the door: the answer to its first telling of the ask is held back until that run has landed,
/// so no look hears the run. The serving host keeps what the run made for the first look of the call that asked it,
/// that look is handed it, and the turn goes on: the next ask tells what the program in the answer did.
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
    let mut turn = seat.begins_at(&between.door);
    turn.asked();
    turn.says(HEARD);
    wait_for("the tick's run of the ask", || {
        let made = |receipt: &Value| receipt["verb"] == ASK && receipt["end"] == "Applied";
        turn.seat.home.receipts().iter().any(made).then_some(())
    });
    landed.send(()).expect("the first telling waits");
    let ask = turn.asked();
    let ran = "OBSERVED: the program finished (calls: 0) and answers: \"heard\"";
    assert!(ask.told.contains(ran), "{}", ask.told);
}

/// The taker's word is one look more of its call, under the same key, with `taken` beside it, and it comes once a look
/// was handed the answer. The serving host lets the answer go at it: the word itself, and each look after it, is told
/// that the act is done and nothing beside that.
#[test]
fn after_the_takers_word_the_host_keeps_no_entry_for_the_call() {
    let seat = NativeSeat::by_programs(serves, &[]);
    // Each telling of an ask, and what the door answered it.
    let tellings = Arc::new(Mutex::new(vec![]));
    let between = Between::losing(&seat.home.seats, {
        let tellings = tellings.clone();
        move |call, answer| {
            if call["verb"] == ASK {
                let telling = (call.clone(), answer["result"].clone());
                tellings.lock().expect("the tellings").push(telling);
            }
            false
        }
    });
    let mut turn = seat.begins_at(&between.door);
    turn.asked();
    turn.says(HEARD);
    turn.asked();
    let (word, answered) = wait_for("the taker's word", || {
        let tellings = tellings.lock().expect("the tellings");
        let mut words = tellings.iter().filter(|(call, _)| call["taken"] == true);
        words.next().cloned()
    });
    let tellings = tellings.lock().expect("the tellings").clone();
    let is_a_look = |(call, _): &&(Value, Value)| call["call"] == word["call"] && *call != word;
    let (look, handed) = tellings.iter().rfind(is_a_look).expect("a look");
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

/// The word never comes to the door: it hangs on its way for as long as the turn lasts, and the turn goes on to its
/// whole end. The answer stays its taker's at every look, after a word that the host cannot read too, until the host's
/// bound is reached: it goes first, and each ask in flight stays, the turn's own next one among them.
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

    // One ask more than the bound: the one whose word was lost, the turn's next, which its model did not answer yet,
    // and as many of the same taker's behind that one as it takes.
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

/// While the answer is kept, another key tells the same call, as a look and as its taker's word. The Gate refuses both:
/// told by somebody else it is another request. Nothing is let go: the taker's next look is handed the answer.
#[test]
fn another_key_telling_the_same_call_is_refused_and_its_word_lets_nothing_go() {
    let seat = NativeSeat::by_programs(serves, &[]);
    let (seats, other) = (seat.home.seats.clone(), seat.home.seat("another"));
    // What the door answered the other key, right after a look was handed the answer. The reply of that look is lost.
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
    let mut turn = seat.begins_at(&between.door);
    turn.asked();
    turn.says(HEARD);
    let ask = turn.asked();
    let refused = refused.lock().expect("what the other key is told");
    let words: Vec<&str> = refused.iter().map(word).collect();
    assert_eq!(words, [CALL_ID_REUSED.as_str(); 2]);
    assert_eq!(ask.told.matches(RAN).count(), 1, "{}", ask.told);
}
