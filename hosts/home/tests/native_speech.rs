//! A native seat speaks only into the turn its host opened for this session, and ends it only with the proof of its
//! check and its hand-in.
#[path = "../src/native/speech.rs"]
mod speech;

use core_gate::CallId;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use pack_talk::forms::{End, PostArgs, Posted, ReadTurnArgs, RoomPage, TurnRead, TurnSeen};
use proofs_host::program::{Home, Seat, read, with};
use serde_json::{Value, json};
use speech::{Binding, Evidence, Talk, continue_turn};

struct Writer<'a> {
    home: &'a Home,
    seat: &'a Seat,
    refused: String,
}

impl Talk for Writer<'_> {
    fn read(&mut self, place: Place, args: ReadTurnArgs) -> Option<(TurnSeen, Option<Id>)> {
        let page =
            json!({"room": args.room, "after": null, "rows": null, "order": null, "limit": null});
        let head = &self.home.by(self.seat, "talk.read.room", page)["head"];
        let turn: TurnRead = self
            .home
            .typed(self.seat, &json!(place), "talk.read.turn", &args);
        Some((turn.turn?, read(head)))
    }

    fn post(&mut self, _: CallId, place: Place, args: PostArgs) -> Option<Posted> {
        let answer = self
            .home
            .call_as(self.seat, &json!(place), "talk.turn.post", json!(args));
        if answer["error"].is_object() {
            self.refused = proofs_host::program::word(&answer).to_string();
            return None;
        }
        Some(read(&proofs_host::program::output(answer)))
    }
}

#[test]
fn native_speech() {
    let home = Home::with(&["talk"]);
    home.never_ask();
    let seat = home.seat("writer");
    home.give(seat.holder(), &["memory.read", "talk.read.room"]);
    let post = home.give(seat.holder(), &["talk.turn.post"]);
    let room = home.room(&[&seat]);
    let words = "turn started\nsession: run-10\nasked: test\nsession: run-1";
    let opened = |words: &str, session: &str| {
        let open = with(
            &home.post(&room, words, json!([])),
            json!({"end": "Incomplete"}),
        );
        let turn = home.by(&seat, "talk.turn.post", open)["turn"].take();
        Binding {
            writer: read(&seat.id),
            place: read(&home.place),
            room: read(&room),
            session: session.into(),
            turn: read(&turn),
        }
    };
    let bound = opened(words, "run-10");
    let second = opened("turn started\nsession: run-11", "run-11");
    home.owner(
        "talk.turn.post",
        home.post(&room, "The Owner's, after it", json!([])),
    );
    let mut writer = Writer {
        home: &home,
        seat: &seat,
        refused: String::new(),
    };
    let mut speak = |bound: &Binding, text: &str, end: End, proof: Option<&Evidence>| {
        continue_turn(
            &mut writer,
            bound,
            CallId::of(&[text.as_bytes()]),
            text,
            end,
            proof,
        )
        .is_some()
    };
    let said = || -> Value {
        let seen = home.turns(&room, 5)["turns"].take();
        let turn = seen
            .as_array()
            .unwrap()
            .iter()
            .find(|seen| seen["turn"] == json!(bound.turn))
            .unwrap()
            .clone();
        let words = turn["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|message| message["text"].clone());
        json!([turn["end"], words.collect::<Vec<_>>()])
    };

    assert!(speak(&bound, "checking", End::Incomplete, None));
    let proof = Evidence {
        binding: bound.clone(),
        check_ok: true,
        hand_in_ok: true,
        check_ref: "check-17".into(),
        hand_in_ref: "receipt-45".into(),
    };
    let other = Binding {
        session: "run-1".into(),
        ..bound.clone()
    };
    let unchecked = Evidence {
        check_ok: false,
        ..proof.clone()
    };
    assert!(!speak(&other, "another session's", End::Incomplete, None));
    assert!(!speak(&bound, " ", End::Incomplete, None));
    assert!(!speak(&bound, "no proof", End::Complete, None));
    assert!(!speak(&bound, "no check", End::Complete, Some(&unchecked)));
    assert_eq!(said(), json!(["Incomplete", [words, "checking"]]));
    assert!(speak(&bound, "done", End::Complete, Some(&proof)));
    let whole = json!([
        "Complete",
        [
            words,
            "checking",
            "done\ncheck: check-17\nhand-in: receipt-45"
        ]
    ]);
    assert_eq!(said(), whole);
    assert!(!speak(&bound, "late", End::Incomplete, None));

    // Without the power to post, nothing is said, and nothing in a new turn either.
    let turns = home.turns(&room, 5);
    home.take_back(&post);
    assert!(!speak(&second, "unheard", End::Incomplete, None));
    assert_eq!(writer.refused, "grant.missing_power");
    assert_eq!(home.turns(&room, 5), turns);
}
