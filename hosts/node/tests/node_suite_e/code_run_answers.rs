//! What a program says to the host does not change with the module that runs it, nor with how that is compiled. The
//! programs and what each one said are in `components/code-run-quickjs/answers.txt`.

use core_base::register::Name;
use core_pack_api::ImportAnswer;
use host_node::fenced_js::QuickJs;
use host_node::runner::{GuestStep, InProgramFence};
use serde_json::{Value, json};
use std::{fmt::Write, sync::Arc};

/// The scripted host: a call's answer comes from its verb and its place in the run alone.
fn answer(verb: &str, at: usize) -> ImportAnswer {
    let word = |word| Name::new(word);
    let output = match verb {
        "test.refused" => return ImportAnswer::Refused { word: word("grant.missing_power") },
        "test.held" => return ImportAnswer::held(),
        "test.at_hand" => return ImportAnswer::DoneNotAtHand { word: word("gate.runner_answer_withheld") },
        "test.text" => "plain, not JSON: żółć 🦀".into(),
        "test.bytes" => vec![0xff, 0x00, 0x80, b'a'],
        "test.large" => json!({"text": "row of text, 0123456789. ".repeat(20_000), "at": at}).to_string().into(),
        "memory.search" => (0..40)
            .map(|i| {
                json!({"id": format!("{:032x}", i * 7919 + at), "title": format!("Note {i} of call {at}"),
                    "score": 1.0 / (i as f64 + 1.5), "tags": ["plan", "row", if i % 3 == 0 { "open" } else { "closed" }],
                    "text": "The build ran on the second host and passed. ".repeat(6)})
            })
            .collect::<Value>()
            .to_string()
            .into(),
        _ => json!({"ok": true, "verb": verb, "at": at}).to_string().into(),
    };
    ImportAnswer::Answered { output }
}

/// The fuel of one step when the answers were taken: three of the programs run out of it.
const STEP_FUEL: u64 = 200_000_000;

/// Every call with its arguments, and how the program ended.
fn said(fence: &dyn InProgramFence, code: &str) -> String {
    let (mut all, mut next, mut calls, mut fuel) = (String::new(), None, 0, STEP_FUEL);
    let input = br#"{"asked":"the input","n":12}"#;
    let mut guest = fence.load(code.as_bytes(), input, &mut fuel).unwrap();
    loop {
        match guest.step(next.take(), &mut fuel) {
            GuestStep::Import { import, args } => {
                writeln!(
                    all,
                    "call {} {}",
                    import.as_str(),
                    String::from_utf8_lossy(&args)
                )
                .unwrap();
                next = Some(answer(import.as_str(), calls));
                calls += 1;
                // A call ends the step, and a host gives the next one its whole fuel anew.
                fuel = STEP_FUEL;
                continue;
            }
            GuestStep::Done { output } => {
                writeln!(all, "done {}", String::from_utf8_lossy(&output))
            }
            GuestStep::OutOfFuel => writeln!(all, "out of fuel"),
            GuestStep::Trapped { word } => {
                let held = word == core_pack_api::runner::IMPORT_HELD;
                writeln!(
                    all,
                    "trapped {} held={held} {:?}",
                    word.as_str(),
                    guest.trap_text()
                )
            }
        }
        .unwrap();
        return all;
    }
}

#[test]
fn every_program_says_what_it_always_said() {
    let fence = QuickJs::fence(Arc::default(), Arc::new(|_, _| None));
    let file = include_str!("../../../../components/code-run-quickjs/answers.txt");
    let programs: Vec<_> = file
        .split("//// ")
        .skip(1)
        .map(|p| p.split_once('\n').unwrap())
        .collect();
    assert_eq!(programs.len(), 37);
    for (head, code) in programs {
        let (name, want) = head.split_once(' ').unwrap();
        let said = said(&*fence, code);
        let got = ring::digest::digest(&ring::digest::SHA256, said.as_bytes());
        let short: String = said.chars().take(400).collect();
        assert_eq!(
            core_base::hex::encode(got.as_ref()),
            want,
            "{name} said {short}"
        );
    }
}
