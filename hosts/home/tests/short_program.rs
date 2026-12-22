//! A program that calls the vault's verbs: a held call ends it unless it says what to do with one, the Owner's yes
//! runs the inner act alone and once, and what was committed before the time was up stands.
use core_gate::types::{Receipt, ReceiptEnd};
use proofs_host::program::{Home, read, wait_for, with};
use proofs_host::{refuses, shows};
use serde_json::{Value, json};

const INNER: &str = "model.here.report";

/// A home whose programs may report the models here, which asks the Owner first when `held`.
fn home(held: bool) -> Home {
    let home = Home::with(&["codemode", "model"]);
    home.never_ask();
    let programs = json!(core_pack_api::decls::grant::pack_holder(
        &pack_code_mode::PACK
    ));
    home.give(programs, &["model.here.report"]);
    home.set("codemode.outside_code.review", json!({"Bool": false}));
    if held {
        home.always_ask_about("model.rows");
    }
    home
}

fn program(code: &str) -> Value {
    json!({"code": code, "input": [], "source": "Vault", "framed": [], "imports": ["model.here.report", "missing.verb", "print"], "language": "python"})
}

fn run(home: &Home, code: &str) -> Value {
    home.owner("codemode.execute", program(code))
}

/// How often the inner act was done, by its receipts in the closed vault.
fn reports(home: &mut Home) -> usize {
    home.stop();
    let rows = home.machine.stored_rows();
    home.open();
    let receipts = rows
        .iter()
        .filter(|(key, _)| key.table == core_gate::kinds::TABLE_RECEIPT);
    let receipts = receipts.map(|(_, row)| row.read_in_form::<Receipt>().unwrap());
    let done = |receipt: &Receipt| {
        receipt.verb.as_str() == INNER
            && receipt.end == ReceiptEnd::Applied
            && receipt.outer.is_some()
    };
    receipts.filter(done).count()
}

#[test]
fn approving_a_members_held_call_runs_only_the_inner_act_once() {
    let mut home = home(true);
    let member = home.seat("member");
    home.member(&member);
    home.give(member.holder(), &["model.here.report"]);
    let ran = home.by(
        &member,
        "codemode.execute",
        program("model.here.report()\nprint('after')"),
    );
    // The run ended on the hold; which act it is, only the Owner is told.
    shows!(ran, {"state": {"EndedOnHeld": {"held": null}}, "calls": 1});
    home.restart();
    let named = json!({"run": ran["run"]});
    let seen = home.owner("codemode.status", named.clone());
    assert!(seen["state"]["EndedOnHeld"]["held"].is_string(), "{seen}");
    for verb in ["codemode.resume", "codemode.cancel"] {
        refuses!(home.refused(&member, verb, named.clone()) => "codemode.run_ended");
    }
    assert_eq!(reports(&mut home), 0);
    home.confirm_the_open_ask();
    let done = || (reports(&mut home) == 1).then_some(());
    wait_for("the act that was held", done);
    assert_eq!(home.owner("codemode.status", named), seen);
}

#[test]
fn caught_hold_continues_but_refusal_is_a_different_exception() {
    let home = home(true);
    let output = |ran: &Value| String::from_utf8(read(&ran["output"])).unwrap();
    let caught = run(
        &home,
        "try:\n    model.here.report()\nexcept Held:\n    print('held')\nprint('after')",
    );
    assert_eq!(
        (&caught["state"], output(&caught).as_str()),
        (&json!("Finished"), "held\nafter\n")
    );
    let refused = run(
        &home,
        "try:\n    missing.verb()\nexcept Held:\n    print('held')",
    );
    assert!(refused["state"]["Failed"].is_object(), "{refused}");
    assert_eq!(output(&refused), "Refused: gate.no_such_verb");
}

#[test]
fn imports_share_the_budget_and_expiry_keeps_the_committed_write() {
    let mut home = home(false);
    home.set("codemode.run_deadline_ms", json!({"Int": 2_000}));
    // No call takes long; all of them together do.
    let code = format!("while (true) {{ await globalThis.__callVerb('{INNER}', null); }}");
    let endless = json!({"code": code, "language": "javascript", "imports": [INNER]});
    let ran = home.owner("codemode.execute", with(&program(""), endless));
    assert_eq!(ran["state"], "Expired", "{ran}");
    let calls: usize = read(&ran["calls"]);
    assert!(calls > 1 && reports(&mut home) >= calls - 1, "{ran}");
}

#[test]
fn awaiting_review_does_not_start_the_deadline() {
    let home = home(false);
    home.set("codemode.outside_code.review", json!({"Bool": true}));
    home.set("codemode.run_deadline_ms", json!({"Int": 1}));
    let parked = run(&home, "model.here.report()");
    std::thread::sleep(std::time::Duration::from_millis(5));
    let named = json!({"run": parked["run"]});
    shows!(home.owner("codemode.status", named.clone()), {"state": "AwaitingReview"});
    refuses!(home.owner_refused("codemode.resume", named) => "codemode.review_needed");
}
