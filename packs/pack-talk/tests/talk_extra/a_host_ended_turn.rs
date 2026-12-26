//! A post may say that the words it ends its turn with are the host's own. Every read that gives a turn's mark then gives
//! `HostEnded` on its row; the words stand as they came, and the mark gives nobody anything and takes nothing from them.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use laboratory::*;
use pack_talk::forms::*;
use pack_talk::turn_files::PostInput;
use pack_talk::{verbs, words};
use serde_json::{Value, json};

const ENDED: &str = "its server ended, and with it the session";

/// The post of an end in the host's own words, as a program writes it.
fn by_the_host(post: &PostArgs) -> PostInput {
    let mut post = json!(post);
    post["host_ended"] = json!(true);
    of_json(post)
}

/// A post that goes on with the turn `open`.
fn onto(lab: &Lab, open: Id) -> TurnPlacing {
    TurnPlacing {
        continues: Some(open),
        ..lab.to(&[])
    }
}

/// The mark on the row of a turn in a thread, which every read that gives the turn gives alike.
fn mark(lab: &mut Lab, turn: Id) -> Value {
    let (room, after, rows) = (lab.room.id, None, None);
    let row = lab.read_turn(None, turn).turn.expect("the turn").row;
    let follows = row.follows.expect("the turn it follows");
    let thread = row.thread.expect("its thread");
    let ask = ReadThreadArgs {
        room,
        thread,
        after,
        rows,
    };
    let thread: ThreadPage = lab.done(None, verbs::READ_THREAD, &ask);
    let ask = ReadRepliesArgs {
        room,
        turn: follows,
        after,
        rows,
    };
    let answers: RepliesPage = lab.done(None, verbs::READ_REPLIES, &ask);
    let ask = ReadSpanArgs {
        room,
        after: follows,
        through: turn,
        session: None,
        include_forks: false,
    };
    let span: SpanRead = lab.done(None, verbs::READ_SPAN, &ask);
    for turns in [
        lab.page(None).turns,
        thread.turns,
        answers.replies,
        span.turns,
    ] {
        let given = turns.iter().find(|given| given.turn == turn);
        assert_eq!(given.map(|given| &given.row), Some(&row));
    }
    json!(row.mark)
}

/// The mark is of the turn's newest end: a turn has none while its author's words end it, whatever ended it before. The
/// same in a room with its index and without it.
#[test]
fn every_read_says_that_the_host_wrote_the_words_of_a_turns_end() {
    for indexed in [true, false] {
        let mut lab = Lab::open();
        pack_talk::writes_room_index(indexed);
        let root = lab.post(None, lab.to(&[]), "Is the gate mended?").turn;
        let thread = TurnPlacing {
            thread: Some(root),
            ..lab.to(&[])
        };
        let open = half(thread, "I look.");
        let open = lab.post_with(None, verbs::TURN_POST, &open).turn;
        assert_eq!(mark(&mut lab, open), Value::Null);

        let cut = by_the_host(&half(onto(&lab, open), ENDED));
        assert_eq!(of_json::<PostInput>(json!(cut)), cut);
        let _: Posted = lab.done(None, verbs::TURN_POST, &cut);
        assert_eq!(mark(&mut lab, open), "HostEnded");
        let said = lab.read_turn(None, open).turn.unwrap().messages;
        let said: Vec<_> = said.iter().filter_map(|m| m.text.as_deref()).collect();
        assert_eq!(said, ["I look.", ENDED]);

        lab.post(None, onto(&lab, open), "It is mended.");
        assert_eq!(mark(&mut lab, open), Value::Null);
        pack_talk::writes_room_index(true);
    }
}

/// Who may end a turn stays who might, and a turn of the Owner's stays his own words to the lead.
#[test]
fn the_mark_of_a_host_ended_turn_gives_nothing_and_takes_nothing() {
    let mut lab = Lab::open();
    let [lead, peer] = ["lead", "peer"].map(|label| lab.lead(label));
    let open = half(lab.to(&[]), "Mend the gate.");
    let open = lab.post_with(None, verbs::TURN_POST, &open).turn;
    let end = by_the_host(&turn(onto(&lab, open), ENDED));
    let refused = lab.refused(Some(peer.key), verbs::TURN_POST, &end);
    assert_eq!(refused, words::LINK_REFUSED);
    let _: Posted = lab.done(None, verbs::TURN_POST, &end);

    let page = ReadRoomArgs {
        room: lab.room.id,
        after: None,
        rows: None,
        order: None,
        limit: None,
    };
    let page: RoomPageWithSources = lab.done(Some(lead.key), verbs::READ_ROOM, &page);
    assert_eq!(json!(page.page.turns[0].row.mark), "HostEnded");
    let his: Vec<Id> = page.word_sources.iter().map(|said| said.turn).collect();
    assert_eq!(his, [open]);
}
