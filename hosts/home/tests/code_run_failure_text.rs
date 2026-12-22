//! What a failed program said: a member's code that ends on an uncaught error ends `Failed`, and the run's
//! output is the error's own text, at most 4,096 bytes and never half a character. A resume answers it again,
//! after a stop of the host too, and there is no result to read. Any other end says what it did before.
use proofs_host::kit::Kit;
use proofs_host::program::{Seat, note, output, read, with, word};
use serde_json::{Value, json};

const MOST: usize = 4_096;

struct Desk {
    kit: Kit,
    member: Seat,
}

impl Desk {
    fn new() -> Desk {
        let kit = Kit::new("code", &["notes", "codemode"]);
        kit.set("codemode.outside_code.review", json!({"Bool":false}));
        let member = kit.seat("member");
        let powers = [
            "codemode.execute",
            "codemode.resume",
            "codemode.result.read",
            "memory.read",
            "notes.create",
            "notes.find",
        ];
        kit.give(member.holder(), &powers);
        Desk { kit, member }
    }

    /// One run of the member's: its answer and what it said.
    fn run(&self, language: &str, code: &str, imports: &[&str]) -> (Value, String) {
        let run = json!({"code":code, "input":[], "imports":imports, "source":"Vault", "framed":[], "language":language});
        said(self.kit.by(&self.member, "codemode.execute", run))
    }

    fn resume(&self, run: &Value) -> (Value, String) {
        said(
            self.kit
                .by(&self.member, "codemode.resume", json!({"run":run["run"]})),
        )
    }
}

fn said(run: Value) -> (Value, String) {
    let words = String::from_utf8(read(&run["output"])).unwrap();
    (run, words)
}

#[test]
fn a_members_python_says_why_it_failed_and_its_resume_says_it_again() {
    let mut desk = Desk::new();
    let (first, words) = desk.run("python", "1/0", &[]);
    if words.is_empty() {
        // A host that admits no Python runner starts no Python program, and its run says nothing.
        assert_eq!(
            first["state"],
            json!({"Failed":{"word":"host.fence_not_proved"}})
        );
        return;
    }
    let long = "f".repeat(5_000);
    let cut =
        |head: &str, fill: &str| format!("{head}{}", fill.repeat((MOST - head.len()) / fill.len()));
    let mut failures = vec![];
    for (code, imports, said) in [
        (
            "1/0".into(),
            vec![],
            "ZeroDivisionError: division by zero".into(),
        ),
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
            cut("TypeError: ", "f"),
        ),
    ] {
        let (run, words) = desk.run("python", &code, &imports);
        assert_eq!((&run["state"], words), (&first["state"], said));
        let result = json!({"run":run["run"], "from":0, "len":1000});
        let none = desk.kit.call_as(
            &desk.member,
            &desk.kit.place,
            "codemode.result.read",
            result,
        );
        assert_eq!(word(&none), "codemode.no_result");
        failures.push(run);
    }
    desk.kit.home.restart();
    for run in &failures {
        let (again, _) = desk.resume(run);
        assert_eq!(
            (&again["state"], &again["output"]),
            (&run["state"], &run["output"])
        );
    }
}

#[test]
fn a_run_that_finishes_is_held_or_runs_out_ends_in_the_bytes_it_did() {
    let desk = Desk::new();
    let runs = |code: &str, imports: &[&str]| desk.run("javascript", code, imports);
    let (finished, words) = runs("console.log('no'); finish('forty-two');", &[]);
    assert_eq!(
        (&finished["state"], &*words),
        (&json!("Finished"), "forty-two")
    );
    // The bound falls inside a character, which is left out whole.
    let (_, words) = runs("throw new Error('雪'.repeat(5000));", &[]);
    assert!(
        words.contains("雪雪") && (MOST - 3..=MOST).contains(&words.len()),
        "{}",
        words.len()
    );
    let (budget, words) = runs("while (true) {}", &[]);
    assert_eq!(
        (&budget["state"], &*words),
        (&json!({"Failed":{"word":"host.code_guest.budget"}}), "")
    );
    desk.kit.always_ask_about("notes.rows");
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
    desk.kit.set("codemode.run_deadline_ms", json!({"Int":1}));
    let (late, words) = runs("finish('late');", &[]);
    assert_eq!((&late["state"], &*words), (&json!("Expired"), ""));
    let result = json!({"run":finished["run"], "from":0, "len":1000});
    let result = desk.kit.call_as(
        &desk.member,
        &desk.kit.place,
        "codemode.result.read",
        result,
    );
    assert!(output(result)["bytes"].is_array());
}
