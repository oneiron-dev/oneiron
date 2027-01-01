//! A program that calls the vault's verbs: a held call ends it unless it says what to do with one, who holds the verb's
//! power is told which act is held and can settle nothing with that, the Owner's yes runs the inner act alone and once,
//! and what was committed before the time was up stands.
use crate::typed_program_preparation::apple_launcher;
use core_gate::types::{Receipt, ReceiptEnd};
use proofs_host::program::{Home, Seat, read, wait_for, with};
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

// The sealed macOS Python executable traps on startup. Exercise the same
// effect, grant checks and hold through the serving JavaScript guest.
fn held_program() -> Value {
    if apple_launcher() {
        let code = "await globalThis.__callVerb('model.here.report', null); finish('after');";
        with(
            &program(code),
            json!({"language":"javascript", "imports":[INNER]}),
        )
    } else {
        program("model.here.report()\nprint('after')")
    }
}

fn run(home: &Home, code: &str) -> Value {
    home.owner("codemode.execute", program(code))
}

/// A member's run that ended on the inner act, which waits for the Owner: the member, and what he was answered.
fn held_run(home: &Home) -> (Seat, Value) {
    let member = home.seat("member");
    home.member(&member);
    home.give(member.holder(), &["model.here.report"]);
    let ran = home.by(&member, "codemode.execute", held_program());
    (member, ran)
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
    let (member, ran) = held_run(&home);
    // The run ended on the hold; the member holds the verb's power, so he is told which act it is, as the Owner is.
    assert!(ran["state"]["EndedOnHeld"]["held"].is_string(), "{ran}");
    assert_eq!(ran["calls"], 1);
    home.restart();
    let named = json!({"run": ran["run"]});
    let seen = home.owner("codemode.status", named.clone());
    assert!(seen["state"]["EndedOnHeld"]["held"].is_string(), "{seen}");
    assert_eq!(ran["state"], seen["state"]);
    assert_eq!(home.by(&member, "codemode.status", named.clone()), seen);
    for verb in ["codemode.resume", "codemode.cancel"] {
        refuses!(home.refused(&member, verb, named.clone()) => "codemode.run_ended");
    }
    assert_eq!(reports(&mut home), 0);
    home.confirm_the_open_ask();
    let done = || (reports(&mut home) == 1).then_some(());
    wait_for("the act that was held", done);
    assert_eq!(home.owner("codemode.status", named), seen);
}

/// A guest the Owner gave `codemode.status` holds the verb and not its power, which ships with the member's role: he is
/// shown the member's run, and told that it ended on a hold but not on which act.
#[test]
fn a_caller_without_the_verbs_power_is_told_nothing_of_the_held_act() {
    let home = home(true);
    let guest = home.seat("guest");
    home.owner(
        "grant.give_role",
        json!({"holder": guest.holder(), "role": "guest", "reach": {"At": home.place}}),
    );
    home.give(guest.holder(), &["codemode.status"]);
    let (_, ran) = held_run(&home);
    let seen = home.by(&guest, "codemode.status", json!({"run": ran["run"]}));
    shows!(seen, {"state": {"EndedOnHeld": {"held": null}}, "calls": 1});
}

/// The id is the held act's and no key to its ask. At `checkin.answer` it names no ask, and the member's answer to the
/// ask itself, word for word the Owner's, is refused because the ask is his own; his ended run stays ended.
#[test]
fn the_held_acts_id_gives_a_member_no_way_to_answer_the_ask() {
    let home = home(true);
    let (member, ran) = held_run(&home);
    let asks = home.owner("checkin.open_asks", Value::Null);
    let yes = json!({
        "ask": asks[0]["ask"], "effect": asks[0]["effect"],
        "reply": "ApproveOnce", "proof": "ConfirmByHand",
    });
    let by_the_id = with(&yes, json!({"ask": ran["state"]["EndedOnHeld"]["held"]}));
    let no = with(&yes, json!({"reply": "Deny"}));
    let named = json!({"run": ran["run"]});
    home.refused_each(
        &member,
        json!([
            ["checkin.answer", by_the_id, "checkin.no_such_ask"],
            ["checkin.answer", yes, "checkin.own_ask"],
            ["checkin.answer", no, "checkin.own_ask"],
            ["codemode.resume", named, "codemode.run_ended"],
            ["codemode.cancel", named, "codemode.run_ended"],
        ]),
    );
    // The ask waits for the Owner as it did.
    assert_eq!(home.owner("checkin.open_asks", Value::Null), asks);
}

#[test]
fn caught_hold_continues_but_refusal_is_a_different_exception() {
    let home = home(true);
    let output = |ran: &Value| String::from_utf8(read(&ran["output"])).unwrap();
    let attempt = |verb: &str, python: &str| {
        if !apple_launcher() {
            return run(&home, python);
        }
        let code = format!(
            r#"let out = "";
            try {{ await globalThis.__callVerb('{verb}', null); }}
            catch (e) {{ if (!(e instanceof Held)) throw e; out += "held\n"; }}
            finish(out + "after\n");"#
        );
        home.owner(
            "codemode.execute",
            with(
                &program(&code),
                json!({"language":"javascript","imports":[verb]}),
            ),
        )
    };
    let caught = attempt(
        INNER,
        "try:\n    model.here.report()\nexcept Held:\n    print('held')\nprint('after')",
    );
    assert_eq!(
        (&caught["state"], output(&caught).as_str()),
        (&json!("Finished"), "held\nafter\n")
    );
    let refused = attempt(
        "missing.verb",
        "try:\n    missing.verb()\nexcept Held:\n    print('held')",
    );
    assert!(refused["state"]["Failed"].is_object(), "{refused}");
    let reason = output(&refused);
    if apple_launcher() {
        assert_eq!(
            reason.lines().next(),
            Some("Denied: gate.no_such_verb"),
            "{reason}"
        );
        assert!(
            reason.contains("Denied(gate.no_such_verb) on verb missing.verb"),
            "{reason}"
        );
    } else {
        assert_eq!(reason, "Refused: gate.no_such_verb");
    }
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
