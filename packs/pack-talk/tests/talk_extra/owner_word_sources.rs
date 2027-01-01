//! `word_sources` distinguishes direct Owner posts from relays and jobs.

use crate::laboratory::*;
use core_gate::core_body::part_a::scope::History;
use pack_talk::forms::*;
use pack_talk::verbs;
use serde_json::json;

const TEXT: &str = "Keep the note, carried in at the move, in view.\nSecond line";
/// Turns the Owner's hand posted that are records of the move, as the tools that carried them in worded them.
const RECORDS: [&str; 4] = [
    "ASK-1.md, an ask to you from the bindery, dated 2026-12-01, carried in at the move (a record: open until you answer it; it notifies nobody):\n\nold",
    "ORDER-A.md, carried in at the move, piece 1 of 2:\n\nold order",
    "loop.log, its bytes 0 to 6, carried in at the move:\n\nentry",
    "turns/5/A.json, the answer of the loop's scripts to the turn's request, carried in at the move:\n\n{}",
];

fn sources(page: &RoomPageWithSources) -> Vec<Id> {
    assert!(page.word_sources.iter().all(|source| !source.relayed));
    page.word_sources.iter().map(|source| source.turn).collect()
}

#[test]
fn owner_word_sources() {
    for indexed in [true, false] {
        let mut lab = Lab::open();
        let (owner, peer) = (lab.owner, lab.person("owner"));
        pack_talk::writes_room_index(indexed);
        let hidden = lab.say(None, "before the lead came").turn;
        lab.vault.machine.later(1_000);
        let lead = lab.vault.let_in("lead", Some(lab.room.place));
        lab.join_with(lead.person.0, History::FromNow);
        // The lead is not shown the head of before it came.
        let first = lab.post(None, placing(lab.room.id, None), TEXT);
        let mut quote = turn(lab.to(&[]), TEXT);
        quote.parts[0].quote = Some(QuoteArgs {
            message: first.messages[0],
            start: 0,
            end: 4,
        });
        lab.post_with(Some(peer.key), verbs::TURN_POST, &quote);
        let to_peer = lab
            .post(None, lab.to(&[peer.person.0]), "for the peer")
            .turn;
        let ask = lab.post(Some(lead.key), lab.to(&[owner]), "Which one?");
        let answer = lab
            .post(None, lab.answering(&ask, &[lead.person.0]), "The first")
            .turn;
        for record in RECORDS {
            lab.say(None, record);
        }
        lab.job_end(None, "job ended");
        let part = half(lab.to(&[]), "not yet");
        lab.post_with(None, verbs::TURN_POST, &part);
        let last = lab
            .post(None, lab.to(&[lead.person.0, peer.person.0]), TEXT)
            .turn;
        pack_talk::writes_room_index(true);

        let by = Some(lead.key);
        let mut args = room_args(lab.room.id);
        let bytes = lab.output(by, verbs::READ_ROOM, &args);
        let whole: RoomPageWithSources = decode(&bytes);
        assert_eq!(sources(&whole), [first.turn, answer, last]);
        assert_eq!(whole.page.turns.len(), 12);

        let mut read = |who, args| lab.done::<RoomPageWithSources>(who, verbs::READ_ROOM, &args);
        assert!(sources(&read(None, args)).is_empty());
        let peers = read(Some(peer.key), args);
        assert_eq!(sources(&peers), [hidden, first.turn, to_peer, last]);
        let newest = read(
            by,
            ReadRoomArgs {
                order: Some(RoomOrder::NewestFirst),
                ..args
            },
        );
        assert_eq!(sources(&newest), [last, answer, first.turn]);

        args.rows = Some(1);
        args.limit = Some(BodyLimit(0));
        let headers = read(by, args);
        assert!(headers.page.turns.is_empty());
        assert_eq!(
            headers.page.turn_headers[0].messages[0].text.as_deref(),
            TEXT.lines().next()
        );
        assert_eq!(sources(&headers), [first.turn]);
        args.after = headers.page.next_after.map(RoomFrom::Read);
        args.limit = None;
        assert!(sources(&read(by, args)).is_empty());

        // The page of before is the start of the answer; a tail cut short or untrue is an error.
        let before = raw(&whole.page);
        assert!(bytes.starts_with(&before));
        assert!(
            decode::<RoomPageWithSources>(&before)
                .word_sources
                .is_empty()
        );
        let torn = &bytes[..bytes.len() - 1];
        assert!(postcard::from_bytes::<RoomPageWithSources>(torn).is_err());
        let unknown = raw(&(&whole.page, vec![(id("no turn"), false)]));
        assert!(postcard::from_bytes::<RoomPageWithSources>(&unknown).is_err());
        assert_eq!(of_json::<RoomPageWithSources>(json!(whole)), whole);
    }
}
