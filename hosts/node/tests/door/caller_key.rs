//! A caller's own key at the seats' side of the door: `--as <folder>` proves the caller's calls with it, and signs each act
//! the Gate asks of it before the call is told again.

use super::home;
use core_gate::tables::keys::RECOVERY_WAIT_MS;
use host_node::door::{self, OwnKey, proofs_as};
use proofs_host::program::{Home, Seat, output, said, text, wait_for, word};
use proofs_host::setting_key_power;
use serde_json::{Value, json};
use std::process::Output;

/// A person or an agent let in with a key of their own; a member of the vault, or one who may set the one Setting.
fn seat(home: &Home, kind: &str, label: &str, member: bool) -> Seat {
    let invite = json!({"kind": kind, "label": label, "lasts": 86_400_000, "by_link": false, "asks_account": false});
    let invite = home.owner("people.invite", invite);
    home.owner("people.accept", json!({"invitation": invite["invitation"]}));
    let seat = Seat {
        id: invite["person"].clone(),
        folder: home.file(label),
    };
    let made = home.run([
        "key",
        "new",
        seat.folder.to_str().unwrap(),
        "--person",
        text(&seat.id),
    ]);
    let made: Value = serde_json::from_str(&said(made)).unwrap();
    home.owner("people.enrol_key", made["enrol_key"].clone());
    let (role, powers) = if member {
        (json!("member"), json!([]))
    } else {
        (
            Value::Null,
            json!(["setting.set", setting_key_power(&RECOVERY_WAIT_MS).unwrap()]),
        )
    };
    let give = json!({"holder": seat.holder(), "role": role, "powers": powers, "reach": "Vault", "kind": "Ordinary", "line_maxima": {}, "widens": null});
    home.owner("grant.give", give);
    seat
}

fn set(days: u64) -> Value {
    json!({"key": RECOVERY_WAIT_MS, "place": "Vault", "value": {"Int": days * 86_400_000}})
}

/// The seat's program sets the Setting under the call's name.
fn sets(home: &Home, seat: &Seat, days: u64, call: &str) -> Output {
    home.run_as(
        seat,
        [
            "call",
            "setting.set",
            &set(days).to_string(),
            "--call",
            call,
        ],
    )
}

/// One telling of the same with no program around it: the answer as it is.
fn told(home: &Home, seat: &Seat, days: u64, call: &str) -> Value {
    let proof = proof(home, &seat.key(), call);
    let params = json!({"verb": "setting.set", "as": proof, "call": call, "args": set(days)});
    door::ask(&home.seats, "call", &params).unwrap()
}

fn proof(home: &Home, key: &OwnKey, call: &str) -> Value {
    json!(
        proofs_as(&home.seats, key, &[call.to_owned()])
            .unwrap()
            .remove(0)
    )
}

/// The acts that wait for a signature of `call`, as the bearer of `proof` is shown them.
fn waiting(home: &Home, call: &str, proof: Value) -> Vec<Value> {
    let mut params = json!({"call": call});
    if !proof.is_null() {
        params["as"] = proof;
    }
    let answer = door::ask(&home.seats, "acts_to_sign", &params).unwrap();
    answer["result"]["acts"].as_array().unwrap().clone()
}

/// The program's answer, which names the seat as its actor and says whether it signed.
fn landed(seat: &Seat, output: Output, signed: bool) -> Value {
    assert_eq!(
        String::from_utf8_lossy(&output.stderr).contains("signed "),
        signed,
        "{output:?}"
    );
    let answer: Value = serde_json::from_str(&said(output)).unwrap();
    assert_eq!(answer["answer"], "done", "{answer}");
    assert!(
        answer["receipt"]["actor"]
            .to_string()
            .contains(text(&seat.id)),
        "{answer}"
    );
    answer["receipt"].clone()
}

/// A frame that waits for a signature is shown to the key that must sign it, for its own call alone; its program signs it
/// and tells the call again, which lands once.
#[test]
fn a_pending_signing_request_is_read_by_the_seat_that_asked_for_it_alone() {
    let home = home();
    let [mia, jules] = ["mia", "jules"].map(|label| seat(&home, "Human", label, false));
    home.never_ask();
    let call = "mia's set";
    assert_eq!(word(&told(&home, &mia, 1, call)), "gate.sign_this_first");
    let of = |seat: &Seat, call| proof(&home, &seat.key(), call);
    for nobodys in [Value::Null, of(&jules, call), of(&mia, "another call")] {
        assert!(waiting(&home, call, nobodys).is_empty());
    }
    let frames = waiting(&home, call, of(&mia, call));
    assert_eq!(
        (frames.len(), &frames[0]["signer"]),
        (1, &json!(mia.key().public()))
    );
    let first = landed(&mia, sets(&home, &mia, 1, call), true);
    assert!(waiting(&home, call, of(&mia, call)).is_empty());
    assert_eq!(landed(&mia, sets(&home, &mia, 1, call), false), first);
}

/// Two seats whose writes wait to be signed at once each sign and land their own.
#[test]
fn m2_read_each_signing_prompt_while_both_seats_are_waiting() {
    let home = home();
    let seats = ["mia", "jules"].map(|label| seat(&home, "Human", label, false));
    home.never_ask();
    for seat in &seats {
        assert_eq!(
            word(&told(&home, seat, 1, text(&seat.id))),
            "gate.sign_this_first"
        );
    }
    for seat in &seats {
        let call = text(&seat.id);
        assert_eq!(
            waiting(&home, call, proof(&home, &seat.key(), call)).len(),
            1
        );
    }
    std::thread::scope(|scope| {
        for seat in &seats {
            scope.spawn(|| landed(seat, sets(&home, seat, 1, text(&seat.id)), true));
        }
    });
}

/// A member gives up its own Grant and nobody else's; after it the member holds nothing.
#[test]
fn m2_member_can_renounce_its_own_grant() {
    let home = home();
    let [mia, jules] = ["mia", "jules"].map(|label| seat(&home, "Human", label, true));
    home.never_ask();
    let standing = |seat: &Seat| {
        let shown = home.owner("grant.show", Value::Null);
        let of_the_seat = |grant: &&Value| grant[0]["holder"] == seat.holder();
        let grant = shown["grants"]
            .as_array()
            .unwrap()
            .iter()
            .find(of_the_seat)
            .unwrap();
        (grant[0]["id"].clone(), grant[1] == "Standing")
    };
    let (hers, his) = (standing(&mia).0, standing(&jules).0);
    let gives_up = |grant| {
        home.call_as(
            &mia,
            &Value::Null,
            "grant.take_back",
            json!({"grant": grant}),
        )
    };
    assert_eq!(word(&gives_up(&his)), "grant.missing_power");
    output(gives_up(&hers));
    assert_eq!((standing(&mia).1, standing(&jules).1), (false, true));
    assert!(home.call_as(&mia, &Value::Null, "grant.show", Value::Null)["error"].is_object());
}

fn asks_of(home: &Home, seat: &Seat) -> Vec<Value> {
    let asks = home.owner("checkin.open_asks", Value::Null);
    asks.as_array()
        .unwrap()
        .iter()
        .filter(|ask| ask["asker"] == seat.id)
        .cloned()
        .collect()
}

/// An agent's write the Owner approved lands once, when its seat tells it again; the same act told anew asks anew, one he
/// denied stays refused, and one seat's yes is of no use to another.
#[test]
fn a_held_write_the_owner_approved_lands_once_when_its_seat_tells_it_again() {
    let home = home();
    let [scout, heron] = ["scout", "heron"].map(|label| seat(&home, "Agent", label, false));
    for (seat, days, reply) in [(&scout, 2, "ApproveOnce"), (&heron, 3, "Deny")] {
        let held = told(&home, seat, days, text(&seat.id));
        assert_eq!(held["result"]["answer"], "held", "{held}");
        let ask = asks_of(&home, seat).remove(0);
        let answer = json!({"ask": ask["ask"], "effect": ask["effect"], "reply": reply, "proof": "ConfirmByHand"});
        home.owner("checkin.answer", answer);
    }
    let first = landed(&scout, sets(&home, &scout, 2, text(&scout.id)), true);
    assert_eq!(
        landed(&scout, sets(&home, &scout, 2, text(&scout.id)), false),
        first
    );
    let refused = wait_for("the denied act's end", || {
        let answer = told(&home, &heron, 3, text(&heron.id));
        assert_ne!(answer["result"]["answer"], "done", "{answer}");
        answer["error"].is_object().then_some(answer)
    });
    assert_eq!(word(&refused), "gate.ask_denied");
    for seat in [&scout, &heron] {
        assert_eq!(
            told(&home, seat, 2, &format!("{} anew", seat.id))["result"]["answer"],
            "held"
        );
        assert_eq!(asks_of(&home, seat).len(), 1);
    }
    assert_eq!(
        home.setting(RECOVERY_WAIT_MS.as_str()),
        json!(2 * 86_400_000)
    );
}

/// The start hook shows the Owner his open ask with its identifier; a second person who knows the identifier is not shown
/// the ask and cannot answer it.
#[test]
fn an_ask_is_kept_from_a_second_person_by_the_gates_judgement_not_by_a_secret_identifier() {
    let home = home();
    let others =
        [("Human", "mia"), ("Agent", "scout")].map(|(kind, label)| seat(&home, kind, label, true));
    let agent = seat(&home, "Agent", "asker", false);
    assert_eq!(told(&home, &agent, 2, "held")["result"]["answer"], "held");
    let ask = asks_of(&home, &agent).remove(0);
    let id = text(&ask["ask"]);
    let starts = said(home.run(["hook", "start"]));
    assert!(
        starts.contains(id) && starts.contains(text(&ask["effect"])),
        "{starts}"
    );
    let answer = json!({"ask": ask["ask"], "effect": ask["effect"], "reply": "ApproveOnce", "proof": "ConfirmByHand"});
    for seat in &others {
        assert!(!said(home.run_as(seat, ["hook", "start"])).contains(id));
        let shown = home.call_as(seat, &Value::Null, "checkin.open_asks", Value::Null);
        assert!(!shown.to_string().contains(id), "{shown}");
        let answered = home.call_as(seat, &Value::Null, "checkin.answer", answer.clone());
        assert_ne!(answered["result"]["answer"], "done", "{answered}");
        assert!(asks_of(&home, &agent).contains(&ask));
    }
    home.owner("checkin.answer", answer);
    assert!(!said(home.run(["hook", "start"])).contains(id));
}
