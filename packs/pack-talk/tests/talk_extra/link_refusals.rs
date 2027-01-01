//! Wrong-kind links must work even when the named turn is neither the head nor the newest.

use crate::laboratory::*;
use core_gate::core_body::part_a::scope::History;
use core_pack_api::base::register::Refusal;
use pack_talk::forms::{AskAgain, AskAgainArgs, AskHow, HeadMoveArgs, QuoteArgs};
use pack_talk::{kinds, verbs, words};
use proofs_host::refused;

#[test]
fn indexed_room_link_refusals_name_wanted_ids_and_hide_unseen() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let first = multipart(lab.to(&[]), &["one", "two"]);
    let said = lab.post_with(None, verbs::TURN_POST, &first);
    let [one, last] = said.messages[..] else {
        panic!("two messages")
    };
    lab.vault.machine.later(1_000);
    lab.say(None, "new head");
    let index = lab.rows(&kinds::ROOM_INDEX);
    for suffix in ["/index", "/index/links", "/index/asks"] {
        assert!(index.contains_key(&under(kinds::ROOM_INDEX, room, suffix)));
    }
    let placement = under(kinds::ROOM_BY_PLACE, room, "/by_place");
    assert!(lab.rows(&kinds::ROOM_BY_PLACE).contains_key(&placement));

    let hint = |lab: &mut Lab, named, expected: &str| {
        let mut answer = turn(lab.to(&[]), "reply");
        let mut quote = answer.clone();
        answer.placing.answers = Some(named);
        quote.parts[0].quote = Some(QuoteArgs {
            message: named,
            start: 0,
            end: 1,
        });
        for (post, field, code) in [
            (answer, "answers", "talk.link_refused"),
            (quote, "quote", "talk.quote_refused"),
        ] {
            let why = refused(lab.call(None, verbs::TURN_POST, &post));
            assert_eq!(why.word.as_str(), code);
            assert_eq!(
                why.why,
                format!("{field} names a turn; it takes a message. {expected}")
            );
        }
    };
    let (a, b) = (one.to_hex(), last.to_hex());
    hint(
        &mut lab,
        said.turn,
        &format!("The messages of that turn: {a}, {b}. Its last: {b}."),
    );
    let reply = lab.post(None, lab.answering(&said, &[]), "reply");
    let ask = |turn| AskAgainArgs {
        room,
        ask: AskAgain {
            turn,
            how: AskHow::MakeAgain,
        },
    };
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
    let again = lab.call(None, verbs::TURN_ASK_AGAIN, &ask(one));
    wrong_kind("ask_again", refused(again));

    let mut next = turn(placing(room, None), "next");
    let why = refused(lab.call(None, verbs::TURN_POST, &next));
    assert_eq!(why.word, words::SHAPE_REFUSED);
    let head = reply.turn.to_hex();
    assert_eq!(
        why.why,
        format!(
            "head is left out and the room holds turns: head takes the turn this post follows. \
             The room's head now: {head} (talk.read.room gives it as head)."
        )
    );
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

    let post = multipart(lab.to(&[]), &["part"; 10]);
    let long = lab.post_with(None, verbs::TURN_POST, &post);
    let requester = lab.person("requester");
    let empty = lab.post_with(Some(requester.key), verbs::TURN_ASK_AGAIN, &ask(long.turn));
    assert!(empty.messages.is_empty());
    let ids = long.messages.iter().map(Id::to_hex).collect::<Vec<_>>();
    let shown = ids[..8].join(", ");
    let summary = format!(
        "The messages of that turn: {shown} and 2 more. Its last: {}.",
        ids[9]
    );
    hint(&mut lab, long.turn, &summary);
    hint(&mut lab, empty.turn, "That turn holds no message.");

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
