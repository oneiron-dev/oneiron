//! Wrong-kind links must work even when the named turn is neither the head nor the newest.
mod laboratory;

use core_gate::core_body::part_a::scope::History;
use laboratory::*;
use pack_talk::forms::{AskAgain, AskAgainArgs, AskHow, HeadMoveArgs, PartArgs, QuoteArgs};
use pack_talk::kept_forms::conversation_row_key;
use pack_talk::{kinds, verbs, words};
use proofs_host::refused;

#[test]
fn indexed_room_link_refusals_name_wanted_ids_and_hide_unseen() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let mut first = turn(lab.to(&[]), "one");
    first.parts.push(PartArgs {
        text: "two".into(),
        quote: None,
    });
    let said = lab.post_with(None, verbs::TURN_POST, &first);
    let [one, last] = said.messages[..] else {
        panic!("two messages")
    };
    lab.vault.machine.later(1_000);
    lab.post(None, lab.to(&[]), "new head");
    let prefix = conversation_row_key(room).key;
    let marker = |kind, suffix: &[u8]| RowKey::new(kind, [prefix.as_slice(), suffix].concat());
    let index = lab.rows(&kinds::ROOM_INDEX);
    for suffix in [b"/index".as_slice(), b"/index/links", b"/index/asks"] {
        assert!(index.contains_key(&marker(kinds::ROOM_INDEX, suffix)));
    }
    assert!(
        lab.rows(&kinds::ROOM_BY_PLACE)
            .contains_key(&marker(kinds::ROOM_BY_PLACE, b"/by_place"))
    );

    let mut answer = turn(lab.to(&[]), "reply");
    answer.placing.answers = Some(said.turn);
    let why = refused(lab.call(None, verbs::TURN_POST, &answer));
    let list = format!(
        "The messages of that turn: {}, {}. Its last: {}.",
        one.to_hex(),
        last.to_hex(),
        last.to_hex()
    );
    assert_eq!(why.word, words::LINK_REFUSED);
    assert!(why.why.ends_with(&list), "{why}");
    let mut quote = turn(lab.to(&[]), "quoting");
    quote.parts[0].quote = Some(QuoteArgs {
        message: said.turn,
        start: 0,
        end: 1,
    });
    let why = refused(lab.call(None, verbs::TURN_POST, &quote));
    assert_eq!(why.word, words::QUOTE_REFUSED);
    assert!(why.why.ends_with(&list), "{why}");
    answer.placing.answers = Some(last);
    let reply = lab.post_with(None, verbs::TURN_POST, &answer);

    let wrong_kind = |field: &str, why: Refusal| {
        assert_eq!(why.word, words::LINK_REFUSED);
        assert_eq!(
            why.why,
            format!(
                "{field} names a message; it takes a turn. That message's turn: {}.",
                said.turn.to_hex()
            )
        );
    };
    let wrong = turn(placing(room, Some(one)), "follow");
    wrong_kind("head", refused(lab.call(None, verbs::TURN_POST, &wrong)));
    let mut more = turn(lab.to(&[]), "more");
    more.placing.continues = Some(one);
    wrong_kind(
        "continues",
        refused(lab.call(None, verbs::TURN_POST, &more)),
    );
    more.placing.continues = Some(said.turn);
    let why = refused(lab.call(None, verbs::TURN_POST, &more));
    assert_eq!(why.word, words::LINK_REFUSED);
    assert!(
        why.why
            .contains(&format!("set answers to {}", last.to_hex())),
        "{why}"
    );
    let movement = HeadMoveArgs {
        room,
        from: Some(reply.turn),
        to: one,
    };
    wrong_kind(
        "head.move",
        refused(lab.call(None, verbs::HEAD_MOVE, &movement)),
    );
    let again = AskAgainArgs {
        room,
        ask: AskAgain {
            turn: one,
            how: AskHow::MakeAgain,
        },
    };
    wrong_kind(
        "ask_again",
        refused(lab.call(None, verbs::TURN_ASK_AGAIN, &again)),
    );

    let mut next = turn(placing(room, None), "next");
    let why = refused(lab.call(None, verbs::TURN_POST, &next));
    assert_eq!(why.word, words::SHAPE_REFUSED);
    assert!(why.why.contains(&reply.turn.to_hex()), "{why}");
    next.placing.head = Some(reply.turn);
    let next = lab.post_with(None, verbs::TURN_POST, &next);
    let unknown = id("never posted");
    let wrong = turn(placing(room, Some(unknown)), "wrong head");
    let why = refused(lab.call(None, verbs::TURN_POST, &wrong));
    assert_eq!(why.word, words::LINK_REFUSED);
    assert_eq!(
        why.why,
        format!(
            "head names no turn this act is shown in this room. The room's head now: {}.",
            next.turn.to_hex()
        )
    );

    // FromNow hides the old turn and both its messages, but not the current head.
    lab.vault.machine.later(1_000);
    let late = lab.vault.let_in("late", Some(lab.room.place));
    lab.join_with(late.person.0, History::FromNow);
    lab.vault.machine.later(1_000);
    // The shared post cannot name the old head, even though the Owner can read it.
    let shown = lab.post(None, placing(room, None), "after joining");
    let viewer = Some(late.key);
    let page = lab.page(viewer);
    assert_eq!(page.head, Some(shown.turn));
    assert!(page.turns.iter().all(|t| t.turn != said.turn));
    let mut probe = |target| {
        let mut answer = turn(placing(room, Some(shown.turn)), "answer");
        answer.placing.answers = Some(target);
        let follow = turn(placing(room, Some(target)), "follow");
        [&answer, &follow].map(|post| {
            let why = refused(lab.call(viewer, verbs::TURN_POST, post));
            assert_eq!(why.word, words::LINK_REFUSED);
            for secret in [said.turn, one, last] {
                assert!(!why.why.contains(&secret.to_hex()), "{why}");
            }
            raw(&why)
        })
    };
    let absent = probe(unknown);
    assert_eq!(probe(said.turn), absent);
    assert_eq!(probe(one), absent);
}
