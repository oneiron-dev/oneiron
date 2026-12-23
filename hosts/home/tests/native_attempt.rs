//! One attempt at a model by a native seat: one named call from its first hold to its end; whatever changes on the
//! way closes it for good, and it is never told twice. The Gate here is a stand-in that answers as `core-gate` does.
#[path = "../src/native/attempt.rs"]
mod attempt;

use attempt::{Delivered, Evidence, Pin, State, Step, drive};
use core_gate::types::ReceiptId;
use core_gate::{CallAnswer, CallId, Receipt, ReceiptEnd, judge, kinds};
use core_pack_api::ActInput;
use core_pack_api::base::{Id, Purpose};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use pack_model_routing::forms::{AttemptAnswered, AttemptAsked, Bind};
use pack_model_routing::verbs::ATTEMPT_FREE_UNKEPT;
use serde_json::json;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("native.attempt.test"), &[text.as_bytes()])
}

fn pin() -> Pin {
    Pin {
        offer: "second".into(),
        model: "own/second".into(),
        wire: "wire-second".into(),
        role: "builder".into(),
        cap: 128,
        effort: Some("medium".into()),
    }
}

fn step(words: &str) -> Step {
    let messages = serde_json::from_value(
        json!([{"role": "User", "parts": [{"Text": {"text": words, "signature": null}}]}]),
    )
    .unwrap();
    let mut step = Step {
        session: id("session"),
        turn: id("turn"),
        ordinal: 1,
        operation: "plan".into(),
        digest: id(""),
        messages,
        expiry: Moment(900_000),
    };
    step.digest = step.digest_of();
    step
}

/// The Gate's receipt of the call while it waits for the provider, and once it is applied.
fn receipt(call: CallId, end: ReceiptEnd) -> Receipt {
    let holder = core_pack_api::decls::grant::Holder::person(
        core_pack_api::decls::people::PersonId(id("B")),
    );
    let made_with = (end == ReceiptEnd::Applied)
        .then(|| serde_json::from_value(json!({"model": "own/second"})).unwrap());
    Receipt {
        id: ReceiptId(id(&format!("{end:?}"))),
        call,
        verb: ATTEMPT_FREE_UNKEPT,
        actor: holder,
        for_whom: holder,
        place: Place::whole_world(id("home")),
        at: Moment(1),
        machine: id("machine"),
        under: vec![],
        end,
        word: None,
        changed: vec![RowKey::by_id(kinds::TABLE_WAITING, id("fill"))],
        acts: vec![],
        outer: None,
        proved: None,
        made_with,
        carried: None,
        cost: None,
        partial: false,
        versions_beside: Vec::new(),
    }
}

fn answer(call: CallId) -> AttemptAnswered {
    let terminal =
        json!({"finish": "Stop", "usage": null, "model_answered": "alias", "partial": null});
    serde_json::from_value(json!({"answer": {"Served": {"parts": [], "terminal": terminal}}, "model": "own/second", "locality": "OwnServer", "cost": null, "attempt": call.0})).unwrap()
}

fn wait(state: &mut State, step: &Step) -> Option<CallId> {
    let mut told = None;
    let tell = |call, verb, bytes: Vec<u8>| {
        assert_eq!(verb, ATTEMPT_FREE_UNKEPT);
        let frame: ActInput = proofs_host::decode(&bytes);
        let asked: AttemptAsked = proofs_host::decode(&frame.args);
        assert_eq!(
            (asked.offer.as_str(), asked.call.bind, asked.call.deadline),
            ("second", Bind::Role("builder".into()), Some(step.expiry))
        );
        assert_eq!(asked.call.params["max_output_tokens"], "128");
        told = Some(call);
        CallAnswer::Held {
            held: judge::held_of(call),
            receipt: receipt(call, ReceiptEnd::Held),
        }
    };
    assert!(drive(state, &pin(), step, tell, Evidence::Waiting).is_none());
    told
}

fn end(
    state: &mut State,
    change: impl Fn(&mut Receipt, &mut AttemptAnswered),
) -> Option<Delivered> {
    let State::Held(call, ..) = state else {
        panic!("{state:?}")
    };
    let (mut made, mut served) = (receipt(*call, ReceiptEnd::Applied), answer(*call));
    change(&mut made, &mut served);
    let kept = made.clone();
    let tell = |_, _, _| CallAnswer::Done {
        output: vec![],
        receipt: kept,
    };
    drive(
        state,
        &pin(),
        &step("Make a plan."),
        tell,
        Evidence::End(Some(made), Some(served)),
    )
}

#[test]
fn native_attempt() {
    let mut state = State::New;
    let first = wait(&mut state, &step("Make a plan.")).unwrap();
    assert!(
        matches!(
            Evidence::observing(&state, first),
            Evidence::End(None, None)
        ),
        "it waits for another call"
    );
    assert_eq!(
        wait(&mut state, &step("Make a plan.")),
        Some(first),
        "observed again, the same call"
    );
    let made = end(&mut state, |_, _| ()).unwrap();
    assert_eq!(
        (made.wire.as_str(), made.answer, made.first.call),
        ("wire-second", answer(first), first)
    );
    assert!(
        matches!(state, State::Closed) && wait(&mut state, &step("Make a plan.")).is_none(),
        "never again"
    );

    // Other words under the same name, another's receipt, a cost or another model: closed, with nothing delivered.
    let mut state = State::New;
    wait(&mut state, &step("Make a plan."));
    assert_eq!(wait(&mut state, &step("Make another.")), None);
    let changes: [fn(&mut Receipt, &mut AttemptAnswered); 4] = [
        |made, _| made.place = Place::whole_world(id("elsewhere")),
        |made, _| made.made_with = None,
        |_, served| served.model = "own/first".into(),
        |_, served| served.cost = Some(1),
    ];
    for change in changes {
        let mut state = State::New;
        wait(&mut state, &step("Make a plan."));
        assert!(end(&mut state, change).is_none());
        assert!(matches!(state, State::Closed));
    }
    let forged = Step {
        digest: id("other"),
        ..step("Make a plan.")
    };
    assert_eq!(
        wait(&mut State::New, &forged),
        None,
        "the words are not those of the digest"
    );
}
