use crate::code::{Desk, program};
use crate::typed_program_preparation::apple_launcher;
use proofs_host::program::{Home, note, output, with, word};
use serde_json::{Value, json};

fn desk() -> Desk {
    let home = Home::with(&["notes", "codemode"]);
    home.set("codemode.outside_code.review", json!({"Bool":false}));
    let seat = home.seat("member");
    let powers = [
        "codemode.execute",
        "codemode.resume",
        "codemode.result.read",
        "memory.read",
        "notes.create",
        "notes.find",
    ];
    home.give(seat.holder(), &powers);
    Desk { home, seat }
}

fn result(desk: &Desk, run: &Value) -> Value {
    let args = json!({"run":run["run"],"from":0,"len":1000});
    desk.home
        .call_as(&desk.seat, &desk.home.place, "codemode.result.read", args)
}

#[test]
fn a_members_python_says_why_it_failed_and_its_resume_says_it_again() {
    let mut desk = desk();
    let (first, words) = desk.run(program("1/0", "python", &[]));
    if words.is_empty() {
        // On macOS the sealed system Python can load and trap before the first call.
        let word = if apple_launcher() {
            "host.code_guest_trapped"
        } else {
            "host.fence_not_proved"
        };
        assert_eq!(first["state"], json!({"Failed":{"word":word}}));
        assert_eq!(first["calls"], 0);
        if apple_launcher() {
            desk.home.restart();
            let again = desk.resume(&first);
            assert_eq!(again["output"], json!([]));
            assert_eq!(again["state"], first["state"]);
            assert_eq!(again["calls"], 0);
        }
        return;
    }
    let long = "f".repeat(20_000);
    assert_eq!(words, "ZeroDivisionError: division by zero");
    assert_eq!(word(&result(&desk, &first)), "codemode.no_result");
    let mut failures = vec![first];
    for (code, imports, said) in [
        (
            "import json\njson.loads('')".into(),
            vec!["json.loads"],
            "json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)".into(),
        ),
        // What it printed before is not what the error says, and a refused verb says the Gate's word.
        (
            "print('looking')\nlen(5)".into(),
            vec!["print", "len"],
            "TypeError: object of type 'int' has no len()".into(),
        ),
        (
            "notes.archive('')".into(),
            vec!["notes.archive"],
            "Refused: grant.missing_power".into(),
        ),
        (
            format!("def {long}(a):\n    return a\n{long}()"),
            vec![],
            format!("TypeError: {long}() missing 1 required positional argument: 'a'"),
        ),
    ] {
        let (run, words) = desk.run(program(&code, "python", &imports));
        assert_eq!((&run["state"], words), (&failures[0]["state"], said));
        assert_eq!(word(&result(&desk, &run)), "codemode.no_result");
        failures.push(run);
    }
    desk.home.restart();
    for run in &failures {
        let again = desk.resume(run);
        assert_eq!(
            (&again["state"], &again["output"]),
            (&run["state"], &run["output"])
        );
    }
}

#[test]
fn a_run_that_finishes_is_held_or_runs_out_ends_in_the_bytes_it_did() {
    let desk = desk();
    let runs = |code: &str, imports: &[&str]| desk.run(program(code, "javascript", imports));
    let (finished, words) = runs("console.log('no'); finish('forty-two');", &[]);
    assert_eq!(
        (&finished["state"], &*words),
        (&json!("Finished"), "forty-two")
    );
    // A long error comes home whole.
    let (_, words) = runs("throw new Error('雪'.repeat(20_000));", &[]);
    assert!(words.contains(&"雪".repeat(20_000)), "{}", words.len());
    let (budget, words) = runs("while (true) {}", &[]);
    assert_eq!(
        (&budget["state"], &*words),
        (&json!({"Failed":{"word":"machine.code_guest.budget"}}), "")
    );
    desk.home.always_ask_about("notes.rows");
    let pear = with(
        &note(
            "observation",
            "Pear",
            "The tree by the wall flowers early.",
            &[],
        ),
        json!({"source":"Generated"}),
    );
    let create = format!("await notes.create({pear}); finish('created');");
    let (held, words) = runs(&create, &["notes.create"]);
    assert_eq!(
        (&held["state"], &*words),
        (&json!({"EndedOnHeld":{"held":null}}), "")
    );
    desk.home.set("codemode.run_deadline_ms", json!({"Int":1}));
    let (late, words) = runs("finish('late');", &[]);
    assert_eq!((&late["state"], &*words), (&json!("Expired"), ""));
    assert_eq!(
        output(result(&desk, &finished))["bytes"],
        finished["output"]
    );
}
