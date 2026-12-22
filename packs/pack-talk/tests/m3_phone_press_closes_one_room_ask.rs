//! A card (`talk.turn.choice`) is an ask with options: one press of the Owner's relay (`talk.relay.press`), or his own
//! answer in the room, settles it once.

mod laboratory;

use laboratory::*;
use pack_talk::forms::*;
use pack_talk::{effects, kinds, powers, verbs, words};
use serde_json::json;

const PHONE: &[Name] = &[powers::RELAY_READ, powers::RELAY_PRESS];
const ROUTE: &str = "phone";

struct Cards {
    lab: Lab,
    lead: LetIn,
    relay: LetIn,
    grant: Id,
    seat: (Id, &'static str),
}

fn cards() -> Cards {
    let mut lab = Lab::open();
    let (lead, relay) = (lab.lead("lead"), lab.agent("relay", &[]));
    let grant = lab.delegate(relay, PHONE);
    let seat = (lab.bind(grant, lead, ROUTE), ROUTE);
    Cards {
        lab,
        lead,
        relay,
        grant,
        seat,
    }
}

impl Cards {
    fn card(&mut self, what: &str) -> Posted {
        self.lab.card(self.lead, self.lab.owner, what)
    }
    fn press(&mut self, event: &str, ask: &Posted, option: &str) -> core_gate::types::CallAnswer {
        self.lab.press(self.relay, self.seat, event, ask, option)
    }
    fn won(&mut self, event: &str, ask: &Posted, option: &str) -> Id {
        let answer = done(self.press(event, ask, option), &verbs::RELAY_PRESS);
        decode::<RelayTurn>(&answer.0).turn
    }
    fn open(&mut self) -> Vec<String> {
        let page = self.lab.mail(self.relay, self.seat.0, None);
        said(&page)
            .iter()
            .map(|(_, what)| what.to_string())
            .collect()
    }
}

/// A card out of its bounds is refused; one in them reads back as it was written, and words that look like a card are an
/// ask nobody can press.
#[test]
fn choice_rejects_bad_options_and_bad_recommendation() {
    let mut c = cards();
    let long = "x".repeat(4097);
    let many = (0..17).map(|i| json!({"id": format!("o{i}"), "then": ""}));
    let one = |id: &str| json!([{"id": id, "then": ""}]);
    let rec = |option: &str, why: &str| json!({"option": option, "why": why});
    let good = json!(card_args(c.lab.room.id, c.lab.owner, "  Which?  "));
    let bad = [
        ("what", json!(" \t ")),
        ("what", json!(long)),
        ("options", json!([])),
        ("options", many.collect()),
        (
            "options",
            json!([{"id": "a", "then": ""}, {"id": "a", "then": ""}]),
        ),
        ("options", one("a b")),
        ("options", one(&"a".repeat(65))),
        ("options", json!([{"id": "blue", "then": long}])),
        ("rec", rec("green", "not there")),
        ("rec", rec("BLUE", "another case")),
        ("rec", rec("0", "a place in the list")),
        ("rec", rec("blue", "  ")),
        ("rec", rec("blue", "two\nlines")),
        ("rec", rec("blue", &long)),
    ];
    let key = Some(c.lead.key);
    for (field, value) in bad {
        let mut args = good.clone();
        args[field] = value;
        let args: ChoiceArgs = of_json(args);
        let word = c.lab.refused(key, verbs::TURN_CHOICE, &args);
        assert_eq!(word, words::RELAY_BAD_OPTION, "{field}");
    }
    let mut to_peer: ChoiceArgs = of_json(good.clone());
    to_peer.owner = c.lead.person.0;
    denied(c.lab.call(key, verbs::TURN_CHOICE, &to_peer));
    let args: ChoiceArgs = of_json(good.clone());
    let card = c.lab.post_with_choice(c.lead, &args);
    let words = c.lab.post(key, c.lab.to(&[c.lab.owner]), &good.to_string());
    let page = c.lab.mail(c.relay, c.seat.0, None);
    let ChoiceArgs {
        what, options, rec, ..
    } = args;
    let turn = card.turn;
    let shown = RelayItem::Choice {
        turn,
        what,
        options,
        rec,
    };
    assert_eq!(page.items[0], shown);
    assert!(matches!(&page.items[1], RelayItem::Ask { .. }));
    denied(c.press("e", &words, "blue"));
}

/// A press writes one answer to the lead, by the relay and marked as carried, with the evidence of the press; it wakes
/// the lead once and closes the card everywhere. What the seat may not press tells it nothing.
#[test]
fn relay_press_posts_one_carried_answer_to_lead() {
    let mut c = cards();
    let carrier = c.lab.carrier("carrier");
    let (by, lead) = (Some(carrier.key), c.lead.person.0);
    let card = c.card("Ship it?");
    let reader = c.lab.delegate(c.relay, &[powers::RELAY_READ]);
    let reads = (c.lab.bind(reader, c.lead, "reads"), "reads");
    denied(c.lab.press(c.relay, reads, "e", &card, "r-2"));
    denied(c.lab.press(c.relay, (c.seat.0, "other"), "e", &card, "r-2"));
    for option in ["R-2", "0", "green"] {
        let word = word(c.press("e", &card, option));
        assert_eq!(word, words::RELAY_BAD_OPTION);
    }
    for source in [
        json!(null),
        json!(7),
        json!({"route": ROUTE, "id": " ", "at": 1}),
    ] {
        let more = json!({"ask": card.turn, "option": "r-2", "source": source});
        let args: RelayPressArgs = of_json(c.lab.event(c.seat.0, ROUTE, "e", more));
        let word = c.lab.refused(Some(c.relay.key), verbs::RELAY_PRESS, &args);
        assert_eq!(word, words::RELAY_BAD_SOURCE);
    }
    // The carrier's free words and a member's reply are no answer to a card.
    let (room, ask) = (c.lab.room.id, card.turn);
    let carried = CarryArgs {
        room,
        ask,
        text: "yes".into(),
    };
    let shut = words::RELAY_DENIED;
    assert_eq!(c.lab.refused(by, verbs::TURN_CARRY_ANSWER, &carried), shut);
    let peer = c.lab.person("peer");
    let reply = turn(c.lab.answering(&card, &[lead]), "yes");
    assert_eq!(
        c.lab.refused(Some(peer.key), verbs::TURN_POST, &reply),
        shut
    );

    c.lab.take(by, lead);
    let turn = c.won("e", &card, "r-2");
    let read = c.lab.read_turn(None, turn);
    // In JSON the evidence stands inside the turn it is about.
    assert_eq!(json!(read)["turn"]["relay"]["option"], "r-2");
    let (seen, proof) = (read.turn.unwrap(), read.relay.unwrap());
    assert_eq!(
        (seen.row.author, seen.row.mark),
        (c.relay.person.0, Some(TurnMark::Carried))
    );
    assert_eq!(
        (seen.row.answers, seen.row.addressed_to),
        (Some(card.messages[0]), vec![lead])
    );
    let text = format!(
        "answer to ask {} (ask, carried, not signed by the Owner): r-2: Ship r-2 tonight",
        ask.to_hex()
    );
    assert_eq!(seen.messages[0].text.as_ref(), Some(&text));
    assert_eq!(
        (proof.kind, proof.actor, proof.owner),
        (RelayKind::Press, c.relay.person.0, c.lab.owner)
    );
    assert_eq!(
        (proof.binding, proof.grant, proof.source.id.as_str()),
        (c.seat.0, c.grant, "e")
    );
    assert_eq!(
        (proof.ask, proof.option.as_deref()),
        (Some(ask), Some("r-2"))
    );
    assert!(c.open().is_empty());
    let asks: OpenAsks = c.lab.done(None, verbs::READ_ASKS, &());
    let args = PlaceAsksArgs { room: Some(room) };
    let placed: PlaceAsks = c.lab.done(by, verbs::READ_PLACE_ASKS, &args);
    assert!(asks.asks.is_empty() && placed.items.is_empty());
    assert!(c.lab.take(by, lead).taken);
    assert!(!c.lab.take(by, lead).taken);
}

/// The same event again gives the first answer, after a restart too; another use of its id is a conflict; a taken back
/// Grant presses nothing.
#[test]
fn relay_press_replay_returns_first_answer_only() {
    let mut c = cards();
    let card = c.card("Ship it?");
    let first = c.won("e", &card, "r-2");
    c.lab.vault.reopen();
    let turns = c.lab.page(None).turns.len();
    assert_eq!(c.won("e", &card, "r-2"), first);
    assert_eq!(c.lab.page(None).turns.len(), turns);
    let word = word(c.press("e", &card, "blue"));
    assert_eq!(word, words::RELAY_SOURCE_CONFLICT);
    let open = c.card("And this?");
    c.lab.take_back(c.grant);
    for (event, card) in [("e", &card), ("new", &open)] {
        let word = laboratory::word(c.press(event, card, "r-2"));
        assert!(["grant.missing_power", "relay.denied"].contains(&word.as_str()));
    }
    let asks: OpenAsks = c.lab.done(None, verbs::READ_ASKS, &());
    assert_eq!(asks.asks[0].turn, open.turn);
}

/// Of two presses read at once one wins; the other is refused, and a later one is told that the card is closed.
#[test]
fn two_presses_one_winner_one_closed_refusal() {
    let mut c = cards();
    let card = c.card("Ship it?");
    let kept = c.lab.steps.keep_aside(verbs::RELAY_PRESS);
    c.press("a", &card, "blue");
    let won = c.won("b", &card, "r-2");
    kept.commit();
    proofs_host::refused(c.press("a", &card, "blue"));
    assert_eq!(word(c.press("a", &card, "blue")), words::RELAY_CLOSED);
    assert_eq!(c.lab.rows(&kinds::CHOICE_WINNER).len(), 1);
    let page = c.lab.page(None);
    let answers = page.turns.iter().filter(|t| t.row.answers.is_some());
    assert_eq!(answers.map(|t| t.turn).collect::<Vec<_>>(), [won]);
}

/// The ask of a held act is no card, whatever id a press names: it stays the Owner's own.
#[test]
fn phone_press_cannot_answer_tasks_or_held_act() {
    let mut c = cards();
    let card = c.card("Ship it?");
    let ask_first = c.lab.vault.always_ask_for_effect(effects::ROWS);
    let post = turn(c.lab.to(&[]), "held");
    c.lab.call(Some(c.lead.key), verbs::TURN_POST, &post);
    c.lab.vault.take_back_mode_row(ask_first);
    let held = c.lab.vault.open_asks();
    let turn = held[0].ask.0;
    let ask = Posted { turn, ..card };
    denied(c.press("e", &ask, "ApproveOnce"));
    assert_eq!(c.lab.vault.open_asks(), held);
}

/// A card for one Owner is closed to the other and to his relay. An Owner's own answer settles his card for good.
#[test]
fn press_on_other_owners_card_leaves_it_open() {
    let mut c = cards();
    let second = c.lab.vault.let_in_owner("second owner");
    c.lab.join(second);
    let to = [c.lead.person.0];
    let (mine, his) = (c.card("Mine?"), c.lab.card(c.lead, second.person.0, "His?"));
    assert_eq!(c.open(), ["Mine?"]);
    denied(c.press("e", &his, "r-2"));
    let answer = turn(c.lab.answering(&his, &to), "blue");
    assert_eq!(
        c.lab.refused(None, verbs::TURN_POST, &answer),
        words::RELAY_DENIED
    );
    c.lab.post_with(Some(second.key), verbs::TURN_POST, &answer);
    c.lab.post(None, c.lab.answering(&mine, &to), "blue");
    let again = turn(c.lab.answering(&mine, &to), "r-2");
    assert_eq!(
        c.lab.refused(None, verbs::TURN_POST, &again),
        words::RELAY_CLOSED
    );
    assert_eq!(word(c.press("e", &mine, "r-2")), words::RELAY_CLOSED);
    assert!(c.open().is_empty());
}
