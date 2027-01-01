//! The latest completion determines whether the turn is marked `HostEnded`.

use crate::laboratory::*;
use pack_talk::forms::*;
use pack_talk::turn_files::PostInput;
use pack_talk::{verbs, words};
use serde_json::{Value, json};

const ENDED: &str = "its server ended, and with it the session";

fn by_the_host(post: &PostArgs) -> PostInput {
    let mut post = json!(post);
    post["host_ended"] = json!(true);
    of_json(post)
}

fn onto(lab: &Lab, open: Id) -> TurnPlacing {
    TurnPlacing {
        continues: Some(open),
        ..lab.to(&[])
    }
}

fn marked(lab: &mut Lab, turn: Id, expected: Value) -> TurnSeen {
    let (shown, files) = lab.projected(None, turn);
    assert!(shown.row.thread.is_some() && shown.row.follows.is_some());
    assert_eq!(json!(shown.row.mark), expected);
    assert!(files.is_empty());
    shown
}

#[test]
fn every_read_says_that_the_host_wrote_the_words_of_a_turns_end() {
    for indexed in [true, false] {
        let mut lab = Lab::open();
        pack_talk::writes_room_index(indexed);
        let root = lab.say(None, "Is the gate mended?").turn;
        let thread = TurnPlacing {
            thread: Some(root),
            ..lab.to(&[])
        };
        let open = half(thread, "I look.");
        let open = lab.post_with(None, verbs::TURN_POST, &open).turn;
        marked(&mut lab, open, Value::Null);

        let cut = by_the_host(&half(onto(&lab, open), ENDED));
        assert_eq!(of_json::<PostInput>(json!(cut)), cut);
        let _: Posted = lab.done(None, verbs::TURN_POST, &cut);
        let said = marked(&mut lab, open, json!("HostEnded")).messages;
        let said: Vec<_> = said.iter().filter_map(|m| m.text.as_deref()).collect();
        assert_eq!(said, ["I look.", ENDED]);

        lab.post(None, onto(&lab, open), "It is mended.");
        marked(&mut lab, open, Value::Null);
        pack_talk::writes_room_index(true);
    }
}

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

    let page = room_args(lab.room.id);
    let page: RoomPageWithSources = lab.done(Some(lead.key), verbs::READ_ROOM, &page);
    assert_eq!(json!(page.page.turns[0].row.mark), "HostEnded");
    let his: Vec<Id> = page.word_sources.iter().map(|said| said.turn).collect();
    assert_eq!(his, [open]);
}
