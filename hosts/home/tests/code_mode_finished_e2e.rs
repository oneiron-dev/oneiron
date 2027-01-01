//! A seat's own programs through the live door: they run in the language they say, call only what the seat's Grant
//! gives at that moment, wait for the Owner where he is to be asked, and leave a run that says how they ended.
use crate::typed_program_preparation::apple_launcher;
use host_node::typecheck::DEFAULT_TSRS_REL_PATH;
use pack_code_mode::typed_prepare::MAX_PREPARED_BYTES;
use proofs_host::program::{Home, Seat, shown, word};
use serde_json::{Value, json};
use std::path::Path;

/// The type checker of the test's machine: under the home folder, or beside Cargo's when that home is a scratch one.
fn checker() -> String {
    let homes = [
        std::env::var("HOME").ok(),
        std::env::var("CARGO_HOME")
            .ok()
            .and_then(|cargo| Some(Path::new(&cargo).parent()?.display().to_string())),
    ];
    let found = homes
        .into_iter()
        .flatten()
        .map(|home| Path::new(&home).join(DEFAULT_TSRS_REL_PATH))
        .find(|at| at.is_file());
    found
        .expect("the type checker of this machine")
        .display()
        .to_string()
}

struct Desk {
    home: Home,
    seat: Seat,
}

impl Desk {
    fn new(powers: &[&str]) -> Desk {
        let home = Home::with_env(
            &["notes", "codemode"],
            &[(host_node::typecheck::TSRS_BIN_ENV, &checker())],
        );
        home.never_ask();
        let seat = home.seat("seat");
        home.give(
            seat.holder(),
            &["memory.read", "codemode.execute", "codemode.resume"],
        );
        home.give(seat.holder(), powers);
        Desk { home, seat }
    }

    fn tell(&self, code: &str, language: Option<&str>, imports: &[&str], input: &[u8]) -> Value {
        let mut args = json!({"source": "Vault", "code": code, "input": input, "imports": imports, "framed": []});
        if let Some(language) = language {
            args["language"] = json!(language);
        }
        self.home
            .call_as(&self.seat, &self.home.place, "codemode.execute", args)
    }

    /// The run of a program: its state, and its output as text.
    fn run(&self, code: &str, language: Option<&str>, imports: &[&str]) -> (Value, String) {
        let answer = self.tell(code, language, imports, b"41");
        assert_eq!(answer["result"]["answer"], "done", "{}", shown(&answer));
        let run = answer["result"]["output"].clone();
        let output = written(&run);
        (run, output)
    }
}

fn written(run: &Value) -> String {
    String::from_utf8(serde_json::from_value(run["output"].clone()).unwrap()).unwrap()
}

/// TypeScript when nothing is said, its types checked and the faults told without stopping it, or JavaScript when it is said.
#[test]
fn a_members_typescript_program_runs_through_the_live_door_and_its_erase_waits_for_the_owner() {
    let desk = Desk::new(&["memory.erase"]);
    // Nobody ever set the review of outside code: it is off, and a seat's program runs.
    let review = json!("codemode.outside_code.review");
    let review = desk.home.owner("setting.read", review);
    assert_eq!(
        (&review["value"], &review["source"]),
        (&json!({"Bool": false}), &json!("Default"))
    );
    let (run, output) = desk.run(
        "declare const input: string; declare function finish(text: string): void;\nconst n: number = input;\nfinish(String(Number(n) + 1));",
        None,
        &[],
    );
    assert_eq!((&run["state"], output.as_str()), (&json!("Finished"), "42"));
    let checked = &run["type_diagnostics"];
    if apple_launcher() {
        assert_eq!(
            checked,
            &json!({"status":"failed","diagnostics":[],"truncated":0})
        );
    } else {
        assert_eq!(
            (&checked["status"], &checked["diagnostics"][0]["code"]),
            (&json!("checked"), &json!("TS2322")),
            "{checked}"
        );
        assert_eq!(
            (
                &checked["diagnostics"][0]["line"],
                &checked["diagnostics"][0]["column"]
            ),
            (&json!(2), &json!(7))
        );
    }
    let shadow = "const input = 'own'; finish(input)";
    assert_eq!(desk.run(shadow, Some("javascript"), &[]).1, "own");

    // A program that is none leaves no run, whatever it would have been asked for.
    let long = " ".repeat(MAX_PREPARED_BYTES + 1);
    for (code, input, refusal) in [
        ("const n: = 1;", &b""[..], "codemode.script_refused"),
        (&long, b"", "codemode.script_refused"),
        ("finish(input)", &[0xff], "codemode.input_unreadable"),
    ] {
        assert_eq!(word(&desk.tell(code, None, &[], input)), refusal);
    }

    // A guarded call waits for the Owner: caught as held, or the end of the run.
    let note = desk.home.note("observation", "Quince", "Fruits late", &[])["note"].clone();
    let erase = format!(
        "globalThis.__callVerb('memory.erase', {{table: 'memory.entity', key: {}}})",
        proofs_host::seats::key_of(&note)
    );
    let caught = format!(
        "try {{ await {erase}; }} catch (e) {{ finish([e instanceof Held, e instanceof Denied].join()); }}"
    );
    let (run, output) = desk.run(&caught, Some("javascript"), &["memory.erase"]);
    assert_eq!(
        (&run["state"], output.as_str(), &run["calls"]),
        (&json!("Finished"), "true,false", &json!(1))
    );
    let (run, _) = desk.run(
        &format!("await {erase}; finish('no')"),
        Some("javascript"),
        &["memory.erase"],
    );
    assert!(run["state"]["EndedOnHeld"].is_object(), "{run}");
}

/// A run that stopped goes on for its own seat alone, and with what the seat may do now, not when it began.
#[test]
fn revocation_removes_the_name_and_the_power_even_if_the_pack_can_read() {
    let desk = Desk::new(&["codemode.status"]);
    let (home, seat) = (&desk.home, &desk.seat);
    let find = home.give(seat.holder(), &["notes.find"]);
    let code = "if (typeof notes !== 'undefined') throw Error('still granted');
        try { await globalThis.__callVerb('notes.find', {words: 'x'}); } catch (e) { finish(e.word); }";
    let (stopped, _) = desk.run(code, Some("javascript"), &["notes.find"]);
    assert!(stopped["state"]["Failed"].is_object(), "{stopped}");
    let named = json!({"run": stopped["run"]});
    let other = home.seat("other");
    home.give(other.holder(), &["memory.read", "codemode.resume"]);
    assert_eq!(
        word(&home.call_as(&other, &home.place, "codemode.resume", named.clone())),
        "codemode.not_your_run"
    );
    home.take_back(&find);
    let resumed = home.by(seat, "codemode.resume", named);
    assert_eq!(
        (&resumed["state"], written(&resumed).as_str()),
        (&json!("Finished"), "grant.missing_power")
    );
}
