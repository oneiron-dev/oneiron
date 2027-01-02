//! A caller's own key at the seats' side of the door: `--as <folder>` proves the caller's calls with it, and signs each act
//! the Gate asks of it before the call is told again.

use super::home;
use core_gate::tables::keys::RECOVERY_WAIT_MS;
use host_node::door::{self, proofs_as};
use proofs_host::program::{Home, Seat, output, said, text, wait_for, word};
use proofs_host::setting_key_power;
use serde_json::{Value, json};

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

fn landed(home: &Home, seat: &Seat, days: u64, call: &str, signed: bool) -> Value {
    let output = home.run_as(
        seat,
        [
            "call",
            "setting.set",
            &set(days).to_string(),
            "--call",
            call,
        ],
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr).contains("signed "),
        signed,
        "{output:?}"
    );
    let mut answer: Value = serde_json::from_str(&said(output)).unwrap();
    assert_eq!(answer["answer"], "done", "{answer}");
    assert_eq!(answer["receipt"]["actor"], seat.holder(), "{answer}");
    answer["receipt"].take()
}

// Ask once without letting the CLI sign a pending act.
fn told(home: &Home, seat: &Seat, days: u64, call: &str) -> Value {
    let proof = proof(home, seat, call);
    let params = json!({"verb": "setting.set", "as": proof, "call": call, "args": set(days)});
    door::ask(&home.seats, "call", &params).unwrap()
}

fn proof(home: &Home, seat: &Seat, call: &str) -> Value {
    json!(
        proofs_as(&home.seats, &seat.key(), &[call.to_owned()])
            .unwrap()
            .remove(0)
    )
}

fn waiting(home: &Home, call: &str, proof: Value) -> Vec<Value> {
    let mut params = json!({"call": call});
    if !proof.is_null() {
        params["as"] = proof;
    }
    let answer = door::ask(&home.seats, "acts_to_sign", &params).unwrap();
    answer["result"]["acts"].as_array().unwrap().clone()
}

#[test]
fn a_pending_signing_request_is_read_by_the_seat_that_asked_for_it_alone() {
    let home = home();
    let [mia, jules] = ["mia", "jules"].map(|label| seat(&home, "Human", label, false));
    home.never_ask();
    let call = "mia's set";
    assert_eq!(word(&told(&home, &mia, 1, call)), "gate.sign_this_first");
    let of = |seat: &Seat, call| proof(&home, seat, call);
    for nobodys in [Value::Null, of(&jules, call), of(&mia, "another call")] {
        assert!(waiting(&home, call, nobodys).is_empty());
    }
    let frames = waiting(&home, call, of(&mia, call));
    assert_eq!(
        (frames.len(), &frames[0]["signer"]),
        (1, &json!(mia.key().public()))
    );
    let submit = |signed| landed(&home, &mia, 1, call, signed);
    let first = submit(true);
    assert!(waiting(&home, call, of(&mia, call)).is_empty());
    assert_eq!(submit(false), first);
}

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
        assert_eq!(waiting(&home, call, proof(&home, seat, call)).len(), 1);
    }
    std::thread::scope(|scope| {
        for seat in &seats {
            scope.spawn(|| landed(&home, seat, 1, text(&seat.id), true));
        }
    });
}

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
    let of_another = gives_up(&his);
    assert_eq!(
        of_another["result"]["answer"], "held",
        "the Owner is asked: {of_another}"
    );
    output(gives_up(&hers));
    assert_eq!((standing(&mia).1, standing(&jules).1), (false, true));
    assert!(home.call_as(&mia, &Value::Null, "grant.show", Value::Null)["error"].is_object());
}

fn answer(ask: &Value, reply: &str) -> Value {
    json!({"ask": ask["ask"], "effect": ask["effect"], "reply": reply, "proof": "ConfirmByHand"})
}

fn open_ask(home: &Home, seat: &Seat) -> Value {
    let asks = home.owner("checkin.open_asks", Value::Null);
    let mut waiting = asks
        .as_array()
        .unwrap()
        .iter()
        .filter(|ask| ask["asker"] == seat.id);
    let only = waiting.next().expect("one open ask");
    assert!(waiting.next().is_none(), "{asks}");
    only.clone()
}

#[test]
fn a_held_write_the_owner_approved_lands_once_when_its_seat_tells_it_again() {
    let home = home();
    let [scout, heron] = ["scout", "heron"].map(|label| seat(&home, "Agent", label, false));
    for (seat, days, reply) in [(&scout, 2, "ApproveOnce"), (&heron, 3, "Deny")] {
        let held = told(&home, seat, days, text(&seat.id));
        assert_eq!(held["result"]["answer"], "held", "{held}");
        let ask = open_ask(&home, seat);
        home.owner("checkin.answer", answer(&ask, reply));
    }
    let submit = |signed| landed(&home, &scout, 2, text(&scout.id), signed);
    assert_eq!(submit(true), submit(false));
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
        open_ask(&home, seat);
    }
    assert_eq!(
        home.setting(RECOVERY_WAIT_MS.as_str()),
        json!(2 * 86_400_000)
    );
}

#[test]
fn an_ask_is_kept_from_a_second_person_by_the_gates_judgement_not_by_a_secret_identifier() {
    let home = home();
    let others =
        [("Human", "mia"), ("Agent", "scout")].map(|(kind, label)| seat(&home, kind, label, true));
    let agent = seat(&home, "Agent", "asker", false);
    assert_eq!(told(&home, &agent, 2, "held")["result"]["answer"], "held");
    let ask = open_ask(&home, &agent);
    let id = text(&ask["ask"]);
    let starts = said(home.run(["hook", "start"]));
    assert!(
        starts.contains(id) && starts.contains(text(&ask["effect"])),
        "{starts}"
    );
    let answer = answer(&ask, "ApproveOnce");
    for seat in &others {
        assert!(!said(home.run_as(seat, ["hook", "start"])).contains(id));
        let shown = home.call_as(seat, &Value::Null, "checkin.open_asks", Value::Null);
        assert!(!shown.to_string().contains(id), "{shown}");
        let answered = home.call_as(seat, &Value::Null, "checkin.answer", answer.clone());
        assert_ne!(answered["result"]["answer"], "done", "{answered}");
        assert_eq!(open_ask(&home, &agent), ask);
    }
    home.owner("checkin.answer", answer);
    assert!(!said(home.run(["hook", "start"])).contains(id));
}
