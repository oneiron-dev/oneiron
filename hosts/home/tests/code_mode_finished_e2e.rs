use crate::code::{Desk, checker, program, written};
use crate::typed_program_preparation::apple_launcher;
use host_node::typecheck::TSRS_BIN_ENV;
use pack_code_mode::typed_prepare::MAX_PREPARED_BYTES;
use proofs_host::program::{Home, word};
use serde_json::{Value, json};

fn desk(power: &str) -> Desk {
    let path = checker();
    let home = Home::with_env(
        &["notes", "codemode"],
        &[(TSRS_BIN_ENV, path.to_str().unwrap())],
    );
    home.never_ask();
    let seat = home.seat("seat");
    home.give(
        seat.holder(),
        &["memory.read", "codemode.execute", "codemode.resume"],
    );
    home.give(seat.holder(), &[power]);
    Desk { home, seat }
}

fn typescript(code: &str, input: &[u8]) -> Value {
    json!({"source":"Vault","code":code,"input":input,"imports":[],"framed":[]})
}

fn js(code: &str, imports: &[&str]) -> Value {
    let mut args = program(code, "javascript", imports);
    args["input"] = json!(b"41");
    args
}

#[test]
fn a_members_typescript_program_runs_through_the_live_door_and_its_erase_waits_for_the_owner() {
    let desk = desk("memory.erase");
    // Nobody ever set the review of outside code: it is off, and a seat's program runs.
    let review = json!("codemode.outside_code.review");
    let review = desk.home.owner("setting.read", review);
    assert_eq!(
        (&review["value"], &review["source"]),
        (&json!({"Bool": false}), &json!("Default"))
    );
    let (run, output) = desk.run(typescript(
        "declare const input: string; declare function finish(text: string): void;\nconst n: number = input;\nfinish(String(Number(n) + 1));",
        b"41",
    ));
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
    assert_eq!(desk.run(js(shadow, &[])).1, "own");

    let long = " ".repeat(MAX_PREPARED_BYTES + 1);
    for (code, input, refusal) in [
        ("const n: = 1;", &b""[..], "codemode.script_refused"),
        (&long, b"", "codemode.script_refused"),
        ("finish(input)", &[0xff], "codemode.input_unreadable"),
    ] {
        assert_eq!(word(&desk.tell(typescript(code, input))), refusal);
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
    let (run, output) = desk.run(js(&caught, &["memory.erase"]));
    assert_eq!(
        (&run["state"], output.as_str(), &run["calls"]),
        (&json!("Finished"), "true,false", &json!(1))
    );
    let (run, _) = desk.run(js(
        &format!("await {erase}; finish('no')"),
        &["memory.erase"],
    ));
    assert!(run["state"]["EndedOnHeld"].is_object(), "{run}");
}

#[test]
fn revocation_removes_the_name_and_the_power_even_if_the_pack_can_read() {
    let desk = desk("codemode.status");
    let (home, seat) = (&desk.home, &desk.seat);
    let find = home.give(seat.holder(), &["notes.find"]);
    let code = "if (typeof notes !== 'undefined') throw Error('still granted');
        try { await globalThis.__callVerb('notes.find', {words: 'x'}); } catch (e) { finish(e.word); }";
    let (stopped, _) = desk.run(js(code, &["notes.find"]));
    assert!(stopped["state"]["Failed"].is_object(), "{stopped}");
    let named = json!({"run": stopped["run"]});
    let other = home.seat("other");
    home.give(other.holder(), &["memory.read", "codemode.resume"]);
    assert_eq!(
        word(&home.call_as(&other, &home.place, "codemode.resume", named)),
        "codemode.not_your_run"
    );
    home.take_back(&find);
    let resumed = desk.resume(&stopped);
    assert_eq!(
        (&resumed["state"], written(&resumed).as_str()),
        (&json!("Finished"), "grant.missing_power")
    );
}
