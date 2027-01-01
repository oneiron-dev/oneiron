//! The Owner sets on a binding the highest stored band his phone may show: none named, or a binding of before there was
//! one, is Sensitive.

use crate::laboratory::*;
use crate::relay::{denied, relay_seats};
use core_pack_api::rows::readers::Readers;
use pack_talk::forms::*;
use pack_talk::kept_forms::{conversation_row_key, message_body, message_row_key, turn_row_key};
use pack_talk::{kinds, powers, verbs, words};
use serde_json::{Value, json};

const PHONE: &[Name] = &[powers::RELAY_READ, powers::RELAY_PRESS];
/// Every way to set a ceiling, with the band the binding then holds.
const CEILINGS: [(Option<u8>, u8); 5] = [
    (None, 2),
    (Some(0), 0),
    (Some(1), 1),
    (Some(2), 2),
    (Some(3), 3),
];

fn bind(
    lab: &mut Lab,
    lead: LetIn,
    relay: LetIn,
    route: &str,
    tail: &[u8],
) -> core_gate::types::CallAnswer {
    let grant = lab.delegate(relay, PHONE);
    let args = [raw(&lab.bind_args(grant, lead, route)), tail.to_vec()].concat();
    lab.call_raw(lab.room.place, None, verbs::RELAY_BIND, args)
}

/// A binding row of before the ceiling, and one with each byte after it: no byte reads Sensitive, a band reads as
/// itself, and any other ending is no binding.
#[test]
fn old_binding_defaults_to_sensitive() {
    let (mut lab, lead, relay) = relay_seats();
    lab.post(Some(lead.key), lab.to(&[lab.owner]), "sensitive");
    let ask = restricted(lab.to(&[lab.owner]), "restricted");
    lab.post_with(Some(lead.key), verbs::TURN_POST, &ask);
    let conversation = conversation_row_key(lab.room.id).key;
    let tails: [(&[u8], Option<usize>); 8] = [
        (&[], Some(1)),
        (&[1], Some(0)),
        (&[2], Some(1)),
        (&[3], Some(2)),
        (&[4], None),
        (&[level::SEALED], None),
        (&[0, 0], None),
        (&[2, 2], None),
    ];
    for (tail, items) in tails {
        let route = format!("phone {tail:?}");
        let (binding, grant) = (id(&route), lab.delegate(relay, PHONE));
        let (room, now) = (lab.room, Moment(lab.vault.now()));
        let old = (
            binding,
            grant,
            room.place,
            room.id,
            lead.person.0,
            lab.owner,
            route,
            (now, Vec::<Id>::new()),
        );
        let key = [conversation.as_slice(), b"/relay/", &binding.to_stored()].concat();
        let key = RowKey::new(kinds::RELAY_BINDING, key);
        let body = [raw(&old), tail.to_vec()].concat();
        lab.plant(vec![Draft::new(
            key,
            kinds::RELAY_BINDING,
            room.place,
            body,
        )]);
        match items {
            Some(items) => assert_eq!(lab.mail_texts(relay, binding).len(), items, "{tail:?}"),
            None => {
                let args = lab.mail_args(binding, None, None, 9);
                denied(lab.call(Some(relay.key), verbs::RELAY_READ, &args));
            }
        }
    }
}

/// In JSON a ceiling is a whole number of one byte or left out, and it is the last byte of the bind's form.
#[test]
fn a_ceiling_is_one_byte_after_the_old_form() {
    let [grant, room, lead] = ["grant", "room", "lead"].map(id);
    let old = json!({"grant": grant, "room": room, "lead": lead, "route": "phone"});
    let of = |ceiling: Value| {
        let mut args = old.clone();
        args["ceiling"] = ceiling;
        serde_json::from_value::<RelayBindInput>(args)
    };
    let bytes = raw(&(grant, room, lead, "phone"));
    assert_eq!(raw(&of_json::<RelayBindInput>(old.clone())), bytes);
    assert_eq!(
        raw(&of(json!(3)).unwrap()),
        [bytes.as_slice(), &[3]].concat()
    );
    for wrong in [
        json!(null),
        json!(1.5),
        json!(-1),
        json!(256),
        json!("2"),
        json!(true),
    ] {
        assert!(of(wrong.clone()).is_err(), "{wrong}");
    }
}

/// Each binding shows the mail stored at or under its own ceiling and tells nothing of the rest. A turn is held to the
/// strictest of its rows, and a sealed one or one with readers of its own shows under none.
#[test]
fn pages_check_the_stored_band() {
    let (mut lab, lead, relay) = relay_seats();
    for tail in [&[4u8][..], &[level::SEALED], &[0, 0]] {
        denied(bind(&mut lab, lead, relay, "phone", tail));
    }
    let bound = CEILINGS.map(|(ceiling, band)| {
        let tail = Vec::from_iter(ceiling);
        let answer = bind(&mut lab, lead, relay, &format!("{ceiling:?}"), &tail);
        let output = done(answer, &verbs::RELAY_BIND).0;
        let told: RelayBindOutput = decode(&output);
        assert_eq!(told.notice.is_some(), band < level::SENSITIVE);
        (told.binding, band)
    });
    let root = lab.post(None, lab.to(&[lead.person.0]), "status?");
    // Rows at bands no post writes today.
    let mut mail = Vec::new();
    for (turn_band, message_band) in [
        (0, 0),
        (1, 1),
        (0, 1),
        (2, 2),
        (0, 3),
        (3, 0),
        (4, 4),
        (0, 4),
    ] {
        let text = format!("turn {turn_band}, message {message_band}");
        let (turn, message) = (id(&text), id(&format!("the words of {text}")));
        let (room, to) = (lab.room, [lab.owner]);
        let words = Message {
            turn,
            order: 0,
            parent: None,
            answers: None,
            quote: None,
            end: Some(End::Complete),
        };
        let words = message_body(room.id, &words, text.clone(), message_band).unwrap();
        let key = message_row_key(room.id, turn, message);
        let words = Draft::in_form(key, kinds::MESSAGE, room.place, &words).unwrap();
        let row = lab.turn_row(turn, lead.person.0, &root, &to, room.place, turn_band);
        lab.plant(vec![row, words]);
        mail.push((turn_band.max(message_band), text));
    }
    for (binding, band) in bound {
        let under = mail.iter().filter(|(stored, _)| *stored <= band);
        let under: Vec<_> = under.map(|(_, text)| text.clone()).collect();
        assert_eq!(lab.mail_texts(relay, binding), under, "ceiling {band}");
    }

    let held = turn_row_key(lab.room.id, id(&mail[0].1));
    let readers = Readers::named([lab.owner, lead.person.0, relay.person.0]);
    lab.vault.hold_rows(&[held], readers);
    let rest: Vec<_> = mail
        .iter()
        .skip(1)
        .filter(|(band, _)| *band <= 3)
        .map(|(_, text)| text.clone())
        .collect();
    assert_eq!(lab.mail_texts(relay, bound[4].0), rest);
}

/// A card above a binding's ceiling answers its press as a turn that never was; the binding that shows it settles it.
#[test]
fn press_obeys_the_binding() {
    let (mut lab, lead, relay) = relay_seats();
    let [plain, high] = [("plain", &[][..]), ("high", &[3])].map(|(route, tail)| {
        let bound = done(bind(&mut lab, lead, relay, route, tail), &verbs::RELAY_BIND);
        (decode::<RelayBound>(&bound.0).binding, route)
    });
    let open = lab.card(lead, lab.owner, "Which build?");
    let bid = restricted(lab.to(&[lab.owner]), "Sealed bid?");
    lab.post_with(Some(lead.key), verbs::TURN_POST, &bid);
    let bidder = lab.card(lead, lab.owner, "Which bidder?");
    for option in ["blue", "no such option"] {
        denied(lab.press(relay, plain, "e", &bidder, option));
    }
    done(
        lab.press(relay, high, "e", &bidder, "blue"),
        &verbs::RELAY_PRESS,
    );
    denied(lab.press(relay, plain, "e", &bidder, "blue"));
    assert_eq!(
        word(lab.press(relay, high, "f", &bidder, "r-2")),
        words::RELAY_CLOSED
    );
    done(
        lab.press(relay, plain, "e", &open, "blue"),
        &verbs::RELAY_PRESS,
    );
}
