//! This file pins a known fault; a mend changes these asserts. A made answer its taker never hears: a native builder
//! asks its model, the request leaves, the model answers, and the tick runs the ask's act again with that answer, which
//! makes the answer of the ask. Its taker, the harness, takes it by telling the same call again at each look. The Gate
//! keeps the answer for that one run and never for a repeat; the serving host keeps what the run made for a look of the
//! call that asked it, and hands it over once. Each test loses exactly one thing between the two, with no load and no
//! wait of its own, and asserts what became of the answer and of the turn today. The lines read, in order, and whether
//! the request had left when the answer went: `a_made_answer_its_taker_never_hears.md`, beside this file.
#![cfg(target_os = "linux")]

#[path = "../src/inference.rs"]
mod inference;
#[allow(dead_code)]
#[path = "../src/native/mod.rs"]
mod native;

use core_gate::Ports;
use host_home::linked;
use host_node::program::{Units, serve_with_units};
use proofs_host::between::Between;
use proofs_host::program::wait_for;
use proofs_host::seats::native_seat::NativeSeat;
use serde_json::Value;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, mpsc};

/// The verb of a native builder's ask of its model: its first telling, and each look at it after.
const ASK: &str = "model.attempt.free.unkept";

/// What the model answers: a program that does nothing but finish on a word.
const HEARD: &str = "finish('heard');";

/// The words the turn ends on when the answer of its ask is gone.
const THOSE_WORDS: &str = concat!(
    "native: the turn did not end whole: program was not answered: ",
    "the ask ended with no answer to hand over"
);

fn ports(ports: &mut Ports) {
    inference::configure_ports(ports);
    native::ports::configure_ports(ports);
}

/// `oneiron run`, with other units than this machine's.
fn serves(units: Units, vault: [&str; 2], flags: &[&str]) -> ExitCode {
    let quote = native::ports::quote;
    serve_with_units("oneiron", linked::linked, ports, quote, units, vault, flags)
}

/// FOUND: the loss today. The reply of the one look that the made answer is handed over in is lost after the look
/// landed: the serving host let the answer go as it handed it over, the next look is told that the act is done and
/// nothing beside it, and the turn ends on those words. The request had left: the model was asked and answered, and the
/// tick's run made the answer ("Applied") that went in the lost reply.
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
    assert_eq!(turn.did_not_end_whole(), THOSE_WORDS);
    let lost = lost.lock().expect("the lost reply").take();
    let lost = lost.expect("a reply that handed the answer over");
    let handed = &lost["result"]["native"];
    assert_eq!(handed["made"]["end"], "Applied", "{handed}");
    let output = handed["output_raw"].as_str().unwrap_or_default();
    assert!(!output.is_empty(), "{handed}");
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
