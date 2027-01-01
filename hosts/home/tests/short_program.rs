use crate::code::{program as script, written};
use crate::typed_program_preparation::apple_launcher;
use proofs_host::program::{Home, read, wait_for, with};
use proofs_host::{refuses, shows};
use serde_json::{Value, json};

const INNER: &str = "model.here.report";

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

// Sealed macOS Python traps on startup. Use the same public grant and hold
// operations through JavaScript there, retaining Python's own exception checks elsewhere.
fn call(verb: &str, python: &str, javascript: &str) -> Value {
    if apple_launcher() {
        script(javascript, "javascript", &[verb])
    } else {
        script(python, "python", &[INNER, "missing.verb", "print"])
    }
}

fn reports(home: &Home) -> usize {
    home.receipts()
        .iter()
        .filter(|row| row["verb"] == INNER && row["end"] == "Applied" && !row["outer"].is_null())
        .count()
}

#[test]
fn approving_a_members_held_call_runs_only_the_inner_act_once() {
    let mut home = home(true);
    let member = home.seat("member");
    home.member(&member);
    home.give(member.holder(), &[INNER]);
    let guest = home.seat("guest");
    home.owner(
        "grant.give_role",
        json!({"holder": guest.holder(), "role": "guest", "reach": {"At": home.place}}),
    );
    home.give(guest.holder(), &["codemode.status"]);
    let script = call(
        INNER,
        "model.here.report()\nprint('after')",
        "await globalThis.__callVerb('model.here.report', null); finish('after');",
    );
    let ran = home.by(&member, "codemode.execute", script);
    let named = json!({"run":ran["run"]});
    assert!(ran["state"]["EndedOnHeld"]["held"].is_string(), "{ran}");
    assert_eq!(ran["calls"], 1);
    let redacted = home.by(&guest, "codemode.status", named.clone());
    shows!(redacted, {"state": {"EndedOnHeld": {"held": null}}, "calls": 1});

    // A held ID is not an AskId. The caller cannot settle their own ask either.
    let asks = home.owner("checkin.open_asks", Value::Null);
    assert_eq!(asks.as_array().unwrap().len(), 1, "{asks}");
    assert!(
        asks[0]["ask"].is_string() && !asks[0]["effect"].is_null(),
        "{asks}"
    );
    let yes = json!({
        "ask": asks[0]["ask"], "effect": asks[0]["effect"],
        "reply": "ApproveOnce", "proof": "ConfirmByHand",
    });
    let by_the_id = with(&yes, json!({"ask": ran["state"]["EndedOnHeld"]["held"]}));
    let no = with(&yes, json!({"reply": "Deny"}));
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
    assert_eq!(home.owner("checkin.open_asks", Value::Null), asks);
    home.restart();
    assert_eq!(home.by(&guest, "codemode.status", named.clone()), redacted);
    let seen = home.owner("codemode.status", named.clone());
    assert!(seen["state"]["EndedOnHeld"]["held"].is_string(), "{seen}");
    assert_eq!(ran["state"], seen["state"]);
    assert_eq!(home.by(&member, "codemode.status", named.clone()), seen);
    for verb in ["codemode.resume", "codemode.cancel"] {
        refuses!(home.refused(&member, verb, named.clone()) => "codemode.run_ended");
    }
    assert_eq!(reports(&home), 0);
    home.confirm_the_open_ask();
    wait_for("the act that was held", || {
        (reports(&home) > 0).then_some(())
    });
    assert_eq!(reports(&home), 1);
    assert_eq!(home.owner("codemode.status", named), seen);
}

#[test]
fn caught_hold_continues_but_refusal_is_a_different_exception() {
    let home = home(true);
    let attempt = |verb: &str, python: &str| {
        let code = format!(
            r#"let out = "";
            try {{ await globalThis.__callVerb('{verb}', null); }}
            catch (e) {{ if (!(e instanceof Held)) throw e; out += "held\n"; }}
            finish(out + "after\n");"#
        );
        home.owner("codemode.execute", call(verb, python, &code))
    };
    let caught = attempt(
        INNER,
        "try:\n    model.here.report()\nexcept Held:\n    print('held')\nprint('after')",
    );
    assert_eq!(
        (&caught["state"], written(&caught).as_str()),
        (&json!("Finished"), "held\nafter\n")
    );
    let refused = attempt(
        "missing.verb",
        "try:\n    missing.verb()\nexcept Held:\n    print('held')",
    );
    assert!(refused["state"]["Failed"].is_object(), "{refused}");
    let reason = written(&refused);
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
    let home = home(false);
    home.set("codemode.run_deadline_ms", json!({"Int": 2_000}));
    // No call takes long; all of them together do.
    let code = format!("while (true) {{ await globalThis.__callVerb('{INNER}', null); }}");
    let ran = home.owner("codemode.execute", script(&code, "javascript", &[INNER]));
    assert_eq!(ran["state"], "Expired", "{ran}");
    let calls: usize = read(&ran["calls"]);
    assert!(calls > 1 && reports(&home) >= calls - 1, "{ran}");
}

#[test]
fn awaiting_review_does_not_start_the_deadline() {
    let home = home(false);
    home.set("codemode.outside_code.review", json!({"Bool": true}));
    home.set("codemode.run_deadline_ms", json!({"Int": 1}));
    let parked = home.owner(
        "codemode.execute",
        script(
            "model.here.report()",
            "python",
            &[INNER, "missing.verb", "print"],
        ),
    );
    std::thread::sleep(std::time::Duration::from_millis(5));
    let named = json!({"run": parked["run"]});
    shows!(home.owner("codemode.status", named.clone()), {"state": "AwaitingReview"});
    refuses!(home.owner_refused("codemode.resume", named) => "codemode.review_needed");
}
