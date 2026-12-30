//! The entry that fills the context board's port `board.section`: the port is the board's own.

use pack_talk::board_section::{FILL, PORT};

/// The port this pack fills and its operation are the board's own, by name.
#[test]
fn the_port_this_pack_fills_and_its_operation_are_the_boards_own_names() {
    assert_eq!(
        (PORT, FILL),
        (
            pack_context_board::port::SECTION,
            pack_context_board::port::FILL
        )
    );
}

use crate::laboratory::*;
use core_pack_api::CompiledBody;
use forms_board::{
    BuildArgs, CellValue, Frame, Part, SectionAnswer, SectionRequest, TypedRow, WhoFilter,
};
use pack_context_board::verbs::FRAME_PEEK;
use pack_talk::forms::TurnPlacing;
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use pack_talk::verbs::{BOARD_SECTION, READ_ROOM, READ_THREAD, TURN_POST};

// The section is a port entry, not a caller verb. Exercise its typed answer over
// the real reader's narrowed room view; the frame below also goes through the port.
fn fill(lab: &mut Lab, who: Who, request: &SectionRequest) -> Result<SectionAnswer, Name> {
    let input = proofs_host::frame(raw(request));
    lab.steps.next(READ_ROOM, move |call| {
        pack_talk::body().call(&BOARD_SECTION, call.cx, call.view, &input, call.core)
    });
    match lab.call(who, READ_ROOM, &()) {
        core_gate::CallAnswer::Done { output, .. } => Ok(decode(&output)),
        other => Err(word(other)),
    }
}

fn request() -> SectionRequest {
    SectionRequest {
        part: Part::State,
        message: None,
        budget_tokens: 4096,
        rows_max: 10,
        after: None,
        layout: Default::default(),
    }
}

fn reply(room: Id, root: Id, head: Id) -> TurnPlacing {
    TurnPlacing {
        thread: Some(root),
        ..placing(room, Some(head))
    }
}

fn cell<'a>(row: &'a TypedRow, name: &str) -> &'a CellValue {
    &row.cells
        .iter()
        .find(|cell| cell.label == name)
        .unwrap()
        .value
}

#[test]
fn board_section_lists_active_unread_threads_newest_first_and_clears_after_reply() {
    let board = Build::default().with_pack(
        pack_context_board::declaration(),
        pack_context_board::body(),
    );
    let mut lab = Lab::with(pack_talk::declaration(), board);
    let who = Some(lab.person("writer").key);
    let room = lab.room.id;
    let a = lab.post(None, lab.to(&[]), "first topic").turn;
    let b = lab.post(None, lab.to(&[]), "second topic").turn;
    let older = lab.post(who, reply(room, b, b), "older").turn;
    let first = lab.post(who, reply(room, a, a), "one").turn;
    let last = lab.post(who, reply(room, a, first), "two\nlines").turn;
    let latest = turn_row_key(room, last);
    let previous = turn_row_key(room, older);
    let section: SectionAnswer = fill(&mut lab, None, &request()).unwrap();
    assert_eq!(section.total, 2);
    assert_eq!(section.counts[0].label, "unread_threads");
    assert_eq!(section.counts[0].count, 2);
    assert_eq!(section.counts[0].rows, [latest.clone(), previous.clone()]);
    let row = &section.rows[0];
    assert_eq!(row.key, latest);
    assert_eq!(section.rows[1].key, previous);
    assert!(row.pinned);
    assert_eq!(row.verbs, [READ_THREAD, TURN_POST]);
    assert_eq!(cell(row, "kind"), &CellValue::Text("thread_reply".into()));
    assert_eq!(cell(row, "thread"), &CellValue::Row(turn_row_key(room, a)));
    assert_eq!(cell(row, "unread_replies"), &CellValue::Int(2));
    assert_eq!(cell(row, "reply_count"), &CellValue::Int(2));
    assert_eq!(cell(row, "excerpt"), &CellValue::Text("two lines".into()));

    let peek = BuildArgs {
        run: id("run"),
        step: id("step"),
        turn: None,
        part: Part::State,
        message: None,
        budget_tokens: None,
        base: None,
        filler: Some(pack_talk::PACK),
    };
    let frame: Frame = lab.done(None, FRAME_PEEK, &peek);
    let talk = frame
        .sections
        .iter()
        .find(|s| s.key == pack_talk::PACK.as_str())
        .unwrap();
    assert!(talk.lines.iter().any(|line| {
        line.row.as_ref() == Some(&latest) && line.pinned && line.text.contains("two lines")
    }));

    let mut page = request();
    page.rows_max = 1;
    let top: SectionAnswer = fill(&mut lab, None, &page).unwrap();
    assert_eq!(top.rows, section.rows[..1]);
    page.after = Some(latest);
    let next: SectionAnswer = fill(&mut lab, None, &page).unwrap();
    assert_eq!(next.rows, section.rows[1..]);
    lab.post(None, reply(room, a, last), "caught up");
    let cleared: SectionAnswer = fill(&mut lab, None, &request()).unwrap();
    assert_eq!(cleared.counts[0].count, 1);
    assert_eq!(cleared.rows, next.rows);
}

#[test]
fn board_section_lists_addressed_turns_and_redacts_erased_message_excerpts() {
    let mut lab = Lab::open();
    let reader = lab.person("reader");
    lab.allow(reader, &[READ_ROOM]);
    let who = Some(reader.key);
    let room = lab.room.id;
    let ask = lab.post(None, lab.to(&[reader.person.0]), "erase these words");
    let root = lab.post(None, lab.to(&[]), "topic").turn;
    let mut addressed = reply(room, root, root);
    addressed.addressed = lab.to(&[reader.person.0]).addressed;
    let named = lab.post(None, addressed, "another request").turn;
    let section: SectionAnswer = fill(&mut lab, who, &request()).unwrap();
    assert_eq!(section.counts[1].label, "addressed");
    assert_eq!(section.counts[1].count, 2);
    assert_eq!(section.rows[0].key, turn_row_key(room, named));
    let trunk = &section.rows[1];
    assert!(!trunk.pinned);
    assert_eq!(trunk.key, turn_row_key(room, ask.turn));
    assert_eq!(cell(trunk, "kind"), &CellValue::Text("addressed".into()));
    assert_eq!(
        cell(trunk, "excerpt"),
        &CellValue::Text("erase these words".into())
    );
    lab.post(who, reply(room, root, named), "answered");
    lab.vault.erase(
        &message_row_key(room, ask.turn, ask.messages[0]),
        lab.room.place,
    );
    let redacted: SectionAnswer = fill(&mut lab, who, &request()).unwrap();
    assert_eq!(redacted.total, 1);
    assert_eq!(redacted.rows[0].key, trunk.key);
    assert_eq!(
        cell(&redacted.rows[0], "excerpt"),
        &CellValue::Text(String::new())
    );
}

#[test]
fn board_section_private_thread_is_hidden_from_non_members() {
    let mut lab = Lab::open();
    let room = lab.make_room(inside(lab.room.place, "room"));
    let private = inside(lab.room.place, "private");
    let member = lab.person("member");
    let outside = lab.person("trunk author");
    for reader in [member, outside] {
        lab.allow(reader, &[READ_ROOM]);
    }
    lab.enter(room);
    lab.join(member);
    lab.join(outside);
    let root = lab.post(Some(outside.key), lab.to(&[]), "shared").turn;
    lab.private_thread(private, member);
    lab.enter(Room {
        place: private,
        ..room
    });
    let first = lab
        .post(Some(member.key), reply(room.id, root, root), "inside")
        .turn;
    let last = lab
        .post(None, reply(room.id, root, first), "private words")
        .turn;
    let shown: SectionAnswer = fill(&mut lab, Some(member.key), &request()).unwrap();
    assert_eq!(shown.rows[0].key, turn_row_key(room.id, last));
    let hidden: SectionAnswer = fill(&mut lab, Some(outside.key), &request()).unwrap();
    assert!(hidden.rows.is_empty());
    assert_eq!(hidden.total, 0);
    assert!(
        hidden
            .counts
            .iter()
            .all(|c| c.count == 0 && c.rows.is_empty())
    );
}

#[test]
fn board_section_filters_the_state_window_without_changing_counts() {
    let mut lab = Lab::open();
    let reader = lab.person("reader");
    lab.allow(reader, &[READ_ROOM]);
    let who = Some(reader.key);
    let ask = lab.post(None, lab.to(&[reader.person.0]), "question");
    let mut page = request();
    page.layout.folded = true;
    page.layout.who = Some(WhoFilter::Mine);
    let folded: SectionAnswer = fill(&mut lab, who, &page).unwrap();
    assert!(folded.rows.is_empty());
    assert_eq!(folded.total, 1);
    page.layout.keep.push(turn_row_key(lab.room.id, ask.turn));
    page.layout.who = Some(WhoFilter::Actor(lab.owner));
    page.layout.status.push("addressed".into());
    let kept: SectionAnswer = fill(&mut lab, who, &page).unwrap();
    assert_eq!(kept.rows.len(), 1);
    assert_eq!(kept.counts, folded.counts);
    page.layout.status = vec!["unread_threads".into()];
    let filtered: SectionAnswer = fill(&mut lab, who, &page).unwrap();
    assert!(filtered.rows.is_empty());
    page.layout.who = Some(WhoFilter::Group(id("group")));
    assert_eq!(
        fill(&mut lab, who, &page).unwrap_err(),
        pack_talk::words::NOT_BUILT
    );
    page.part = Part::Query;
    let empty: SectionAnswer = fill(&mut lab, who, &page).unwrap();
    assert_eq!(empty, SectionAnswer::default());
}

fn stamped_participants(lab: &mut Lab, id: Id) -> Vec<Id> {
    use core_pack_api::rows::conversation::{TABLE_TURN, TurnBody};
    use pack_talk::kept_forms::TurnKept;

    let key = turn_row_key(lab.room.id, id);
    let body: TurnBody = lab.rows(&TABLE_TURN)[&key].read_in_form().unwrap();
    let kept: TurnKept = core_pack_api::rows::form::decode(&body.kept).unwrap();
    kept.thread_participants
}

#[test]
fn thread_participant_index_stays_constant_size_across_long_thread_and_handles_erased_turn() {
    use pack_talk::kept_forms::conversation_row_key;
    use pack_talk::kinds::ROOM_INDEX;

    let mut lab = Lab::open();
    let agent = lab.lead("Agent A");
    let room = lab.room.id;
    let root = lab.post(None, lab.to(&[]), "topic").turn;
    let first = lab.post(None, reply(room, root, root), "first reply").turn;
    let mut head = first;
    for _ in 0..60 {
        head = lab
            .post(None, reply(room, root, head), "another reply")
            .turn;
    }
    let mut addressed = reply(room, root, head);
    addressed.addressed = lab.to(&[lab.owner]).addressed;
    let a = lab.post(Some(agent.key), addressed, "for you").turn;
    assert!(stamped_participants(&mut lab, a).is_empty());
    let next = lab.post(None, reply(room, root, a), "thanks").turn;
    assert_eq!(stamped_participants(&mut lab, next), [agent.person.0]);
    let b = lab
        .post(Some(agent.key), reply(room, root, next), "more")
        .turn;
    let head = lab.post(None, reply(room, root, b), "both stand").turn;
    assert_eq!(stamped_participants(&mut lab, head), [agent.person.0]);

    let prefix = [
        conversation_row_key(room).key.as_slice(),
        b"/index/p/",
        &root.to_stored(),
    ]
    .concat();
    let rows = lab.rows(&ROOM_INDEX);
    let indexed = |author: Id| {
        let key = RowKey::new(
            ROOM_INDEX,
            [prefix.as_slice(), &author.to_stored()].concat(),
        );
        rows[&key].read::<Id>().unwrap()
    };
    assert_eq!(
        rows.keys().filter(|k| k.key.starts_with(&prefix)).count(),
        2
    );
    assert_eq!(indexed(lab.owner), first);
    assert_eq!(indexed(agent.person.0), a);

    lab.vault.erase(&turn_row_key(room, a), lab.room.place);
    let head = lab.post(None, reply(room, root, head), "one stands").turn;
    assert_eq!(stamped_participants(&mut lab, head), [agent.person.0]);
    lab.vault.erase(&turn_row_key(room, b), lab.room.place);
    let last = lab
        .post(None, reply(room, root, head), "neither stands")
        .turn;
    assert!(stamped_participants(&mut lab, last).is_empty());
}

#[test]
fn first_public_thread_post_backfills_prior_replies_across_threads() {
    let mut lab = Lab::open();
    let agent = lab.lead("early writer");
    let room = lab.room.id;
    pack_talk::writes_room_index(false);
    let old = lab.post(None, lab.to(&[]), "old topic").turn;
    let prior = lab
        .post(Some(agent.key), reply(room, old, old), "earlier")
        .turn;
    let head = lab
        .post(None, reply(room, old, prior), "not the newest")
        .turn;
    pack_talk::writes_room_index(true);

    let new = lab.post(None, lab.to(&[]), "new topic").turn;
    lab.post(None, reply(room, new, new), "first indexed reply");
    let next = lab
        .post(None, reply(room, old, head), "back to the old topic")
        .turn;
    assert_eq!(stamped_participants(&mut lab, next), [agent.person.0]);
}

#[test]
fn incomplete_thread_reply_joins_the_index_only_when_completed() {
    let mut lab = Lab::open();
    let agent = lab.lead("writer");
    let room = lab.room.id;
    let root = lab.post(None, lab.to(&[]), "topic").turn;
    let start = half(reply(room, root, root), "in progress");
    let part = lab.post_with(Some(agent.key), TURN_POST, &start).turn;
    let before = lab.post(None, reply(room, root, part), "before").turn;
    assert!(stamped_participants(&mut lab, before).is_empty());
    let mut finish = reply(room, root, part);
    finish.continues = Some(part);
    lab.post(Some(agent.key), finish, "done");
    let after = lab.post(None, reply(room, root, before), "after").turn;
    assert_eq!(stamped_participants(&mut lab, after), [agent.person.0]);
}

fn participants_marker_key(room: Id) -> RowKey {
    use pack_talk::kept_forms::conversation_row_key;
    use pack_talk::kinds::ROOM_INDEX;

    RowKey::new(
        ROOM_INDEX,
        [
            conversation_row_key(room).key.as_slice(),
            b"/index/participants",
        ]
        .concat(),
    )
}

fn participant_family_prefix(room: Id) -> Vec<u8> {
    use pack_talk::kept_forms::conversation_row_key;

    [conversation_row_key(room).key.as_slice(), b"/index/p/"].concat()
}

fn participant_prefix(room: Id, root: Id) -> Vec<u8> {
    [
        participant_family_prefix(room).as_slice(),
        &root.to_stored(),
    ]
    .concat()
}

fn assert_no_participant_index(lab: &mut Lab, room: Id) {
    use pack_talk::kinds::ROOM_INDEX;

    let marker = participants_marker_key(room);
    let family = participant_family_prefix(room);
    let rows = lab.rows(&ROOM_INDEX);
    assert!(
        !rows.contains_key(&marker),
        "unexpected /participants marker at {:?}",
        rows.get(&marker).map(|r| r.place)
    );
    let stray: Vec<_> = rows
        .iter()
        .filter(|(k, _)| k.key.starts_with(&family))
        .map(|(_, r)| r.place)
        .collect();
    assert!(stray.is_empty(), "unexpected PARTICIPANT rows at {stray:?}");
}

fn assert_public_only_participant_index(
    lab: &mut Lab,
    room: Room,
    root: Id,
    expected_authors: &[Id],
) {
    use pack_talk::kinds::ROOM_INDEX;
    use std::collections::BTreeSet;

    let marker = participants_marker_key(room.id);
    let family = participant_family_prefix(room.id);
    let prefix = participant_prefix(room.id, root);
    let rows = lab.rows(&ROOM_INDEX);
    let marker_row = rows
        .get(&marker)
        .expect("/participants marker must stand after public backfill");
    assert_eq!(marker_row.place, room.place);
    let mut authors = BTreeSet::new();
    for (key, row) in &rows {
        if key.key.starts_with(&family) {
            assert_eq!(
                row.place, room.place,
                "every PARTICIPANT row must sit at the room's public place"
            );
        }
        if key.key.starts_with(&prefix) {
            let author = Id::from_stored(&key.key[prefix.len()..]).unwrap();
            authors.insert(author);
        }
    }
    let expected: BTreeSet<Id> = expected_authors.iter().copied().collect();
    assert_eq!(authors, expected);
}

// End-to-end check of the house_access::guard refusal boundary for HolderKind::Person
// non-thread continuations at disjoint private places; kept::tests exercises
// thread_participants and index_post_markers directly.
#[test]
fn private_thread_continuation_without_thread_arg_never_writes_participant_index() {
    use pack_talk::forms::Posted;

    let mut lab = Lab::open();
    let home = lab.room.place;
    let room = lab.make_room(inside(home, "room"));
    let private = inside(home, "private");
    let agent_a = lab.person("Agent A");
    let agent_b = lab.person("Agent B");
    lab.enter(room);
    lab.join(agent_a);
    lab.join(agent_b);

    // Pre-marker trunk root and earlier public thread reply by Agent A.
    pack_talk::writes_room_index(false);
    let root = lab.post(None, lab.to(&[]), "shared topic").turn;
    let prior = lab
        .post(
            Some(agent_a.key),
            reply(room.id, root, root),
            "earlier public reply",
        )
        .turn;
    pack_talk::writes_room_index(true);
    // Index the room with a trunk post while keeping /participants absent.
    lab.post(None, lab.to(&[]), "later trunk turn");
    assert_no_participant_index(&mut lab, room.id);

    // Private thread hanging off the same trunk root at its own disjoint place.
    lab.private_thread(private, agent_b);
    let priv_start = half(reply(room.id, root, root), "private in progress");
    let priv_turn: Posted = decode(
        &done(
            lab.call_at(private, Some(agent_b.key), TURN_POST, &priv_start),
            &TURN_POST,
        )
        .0,
    );

    // Attempt to complete via talk.turn.post with continues: Some(priv_turn) and thread: None.
    let mut cont_no_thread = placing(room.id, Some(priv_turn.turn));
    cont_no_thread.continues = Some(priv_turn.turn);
    let refused_cont = lab.call_at(
        private,
        Some(agent_b.key),
        TURN_POST,
        &turn(cont_no_thread, "private done without thread"),
    );
    assert_eq!(word(refused_cont), pack_talk::words::NOT_IN_ROOM);
    assert_no_participant_index(&mut lab, room.id);

    // Complete the private-thread turn with its thread anchor too: still zero participant index rows.
    let mut cont_with_thread = reply(room.id, root, priv_turn.turn);
    cont_with_thread.continues = Some(priv_turn.turn);
    done(
        lab.call_at(
            private,
            Some(agent_b.key),
            TURN_POST,
            &turn(cont_with_thread, "private done with thread"),
        ),
        &TURN_POST,
    );
    assert_no_participant_index(&mut lab, room.id);

    // Public reply on root backfills cleanly at room.place, stamps Agent A, and excludes Agent B.
    let public_reply = lab
        .post(None, reply(room.id, root, prior), "public follow-up")
        .turn;
    assert_eq!(
        stamped_participants(&mut lab, public_reply),
        [agent_a.person.0]
    );
    let owner = lab.owner;
    assert_public_only_participant_index(&mut lab, room, root, &[agent_a.person.0, owner]);
}

// End-to-end check of the house_access::guard refusal boundary for HolderKind::Person
// stream finishes and ask_again at disjoint private places; kept::tests exercises
// thread_participants and index_post_markers directly.
#[test]
fn private_thread_stream_or_ask_again_never_writes_participant_index() {
    use pack_talk::forms::{
        AskAgain, AskAgainArgs, AskHow, Posted, StreamAppendArgs, StreamBeginArgs, StreamEndArgs,
        StreamEnded, StreamSeen,
    };
    use pack_talk::verbs::{
        STREAM_APPEND, STREAM_BEGIN, STREAM_CANCEL, STREAM_FINISH, TURN_ASK_AGAIN,
    };

    let mut lab = Lab::open();
    let home = lab.room.place;
    let room = lab.make_room(inside(home, "room"));
    let private = inside(home, "private");
    let agent_a = lab.person("Agent A");
    let agent_b = lab.person("Agent B");
    lab.enter(room);
    lab.join(agent_a);
    lab.join(agent_b);

    pack_talk::writes_room_index(false);
    let root = lab.post(None, lab.to(&[]), "shared topic").turn;
    let prior = lab
        .post(
            Some(agent_a.key),
            reply(room.id, root, root),
            "earlier public reply",
        )
        .turn;
    pack_talk::writes_room_index(true);
    lab.post(None, lab.to(&[]), "later trunk turn");
    assert_no_participant_index(&mut lab, room.id);

    lab.private_thread(private, agent_b);
    let priv_turn: Posted = decode(
        &done(
            lab.call_at(
                private,
                Some(agent_b.key),
                TURN_POST,
                &turn(reply(room.id, root, root), "private turn"),
            ),
            &TURN_POST,
        )
        .0,
    );

    // Stream hand-over at the private thread's place writes no participant index rows.
    let begun: StreamSeen = decode(
        &done(
            lab.call_at(
                private,
                Some(agent_b.key),
                STREAM_BEGIN,
                &StreamBeginArgs {
                    placing: reply(room.id, root, priv_turn.turn),
                    quote: None,
                },
            ),
            &STREAM_BEGIN,
        )
        .0,
    );
    let _: StreamSeen = decode(
        &done(
            lab.call_at(
                private,
                Some(agent_b.key),
                STREAM_APPEND,
                &StreamAppendArgs {
                    stream: begun.stream,
                    text: "private stream words".into(),
                },
            ),
            &STREAM_APPEND,
        )
        .0,
    );
    let finish_ans = lab.call_at(
        private,
        Some(agent_b.key),
        STREAM_FINISH,
        &StreamEndArgs {
            stream: begun.stream,
        },
    );
    assert_eq!(word(finish_ans), pack_talk::words::NOT_IN_ROOM);
    let cancelled: StreamEnded = decode(
        &done(
            lab.call_at(
                private,
                Some(agent_b.key),
                STREAM_CANCEL,
                &StreamEndArgs {
                    stream: begun.stream,
                },
            ),
            &STREAM_CANCEL,
        )
        .0,
    );
    assert!(cancelled.posted.is_none());

    // talk.turn.ask_again at the private thread's place writes no participant index rows.
    let ask_again = AskAgainArgs {
        room: room.id,
        ask: AskAgain {
            turn: priv_turn.turn,
            how: AskHow::MakeAgain,
        },
    };
    assert_eq!(
        word(lab.call_at(private, None, TURN_ASK_AGAIN, &ask_again)),
        pack_talk::words::NOT_IN_ROOM
    );
    assert_no_participant_index(&mut lab, room.id);

    // Subsequent public thread post indexes cleanly at room.place and keeps Agent A.
    let public_reply = lab
        .post(None, reply(room.id, root, prior), "public follow-up")
        .turn;
    assert_eq!(
        stamped_participants(&mut lab, public_reply),
        [agent_a.person.0]
    );
    let owner = lab.owner;
    assert_public_only_participant_index(&mut lab, room, root, &[agent_a.person.0, owner]);
}

#[test]
fn foreign_place_participant_index_rows_and_marker_are_ignored_on_public_thread_posts() {
    use core_gate::call::{Measurement, measurement_key};
    use core_gate::kinds::TABLE_MEASUREMENT;
    use pack_talk::forms::{End, Posted, Turn};
    use pack_talk::kept_forms::{conversation_row_key, turn_body};
    use pack_talk::kinds::{ROOM_INDEX, TURN};

    let mut lab = Lab::open();
    let home = lab.room.place;
    let elsewhere = inside(home, "elsewhere");
    let agent_a = lab.person("Agent A");
    let agent_b = lab.person("Agent B");

    // Case 1: a foreign-place /participants marker must not be trusted by read_for_post
    // or thread_participants_for_post (Agent A must not be dropped).
    let room_marker = lab.make_room(inside(home, "room-marker"));
    lab.enter(room_marker);
    lab.join(agent_a);
    pack_talk::writes_room_index(false);
    let root1 = lab.post(None, lab.to(&[]), "topic 1").turn;
    let prior1 = lab
        .post(
            Some(agent_a.key),
            reply(room_marker.id, root1, root1),
            "early A",
        )
        .turn;
    let prior2 = lab
        .post(None, reply(room_marker.id, root1, prior1), "early owner")
        .turn;
    pack_talk::writes_room_index(true);
    lab.post(None, lab.to(&[]), "indexed trunk 1");
    lab.enter(Room {
        place: elsewhere,
        ..room_marker
    });
    lab.plant(vec![Draft::new(
        participants_marker_key(room_marker.id),
        ROOM_INDEX,
        elsewhere,
        Vec::from(*b"indexed by participant"),
    )]);
    lab.enter(room_marker);
    let reply1 = lab
        .post(
            None,
            reply(room_marker.id, root1, prior2),
            "after foreign marker",
        )
        .turn;
    assert_eq!(stamped_participants(&mut lab, reply1), [agent_a.person.0]);

    // Case 2: a foreign-place PARTICIPANT row is skipped in thread_participants_for_post
    // without triggering a miss walk on thread links.
    let room_row = lab.make_room(inside(home, "room-row"));
    lab.enter(room_row);
    lab.join(agent_a);
    lab.join(agent_b);
    let root2 = lab.post(None, lab.to(&[]), "topic 2").turn;
    let pub_a = lab
        .post(
            Some(agent_a.key),
            reply(room_row.id, root2, root2),
            "public A",
        )
        .turn;
    let foreign_key = RowKey::new(
        ROOM_INDEX,
        [
            participant_prefix(room_row.id, root2).as_slice(),
            &agent_b.person.0.to_stored(),
        ]
        .concat(),
    );
    lab.enter(Room {
        place: elsewhere,
        ..room_row
    });
    lab.plant(vec![Draft::new(
        foreign_key,
        ROOM_INDEX,
        elsewhere,
        raw(&pub_a),
    )]);
    lab.enter(room_row);
    let args = turn(reply(room_row.id, root2, pub_a), "public check");
    let (output, receipt) = done(lab.call(None, TURN_POST, &args), &TURN_POST);
    let posted2: Posted = decode(&output);
    assert_eq!(
        stamped_participants(&mut lab, posted2.turn),
        [agent_a.person.0]
    );
    let measured: Measurement = lab.rows(&TABLE_MEASUREMENT)[&measurement_key(&receipt.call)]
        .read()
        .unwrap();
    let thread_link_prefix = [
        conversation_row_key(room_row.id).key.as_slice(),
        b"/index/t/",
        &root2.to_stored(),
    ]
    .concat();
    assert!(
        !measured
            .served
            .iter()
            .any(|k| k.table == ROOM_INDEX && k.key.starts_with(&thread_link_prefix)),
        "foreign-place PARTICIPANT row must be ignored without a miss walk"
    );

    // Case 3: complete_participants skips turns whose stored row.place != place.
    let room_backfill = lab.make_room(inside(home, "room-backfill"));
    lab.enter(room_backfill);
    lab.join(agent_a);
    lab.join(agent_b);
    pack_talk::writes_room_index(false);
    let root3 = lab.post(None, lab.to(&[]), "topic 3");
    let prior3 = lab
        .post(
            Some(agent_a.key),
            reply(room_backfill.id, root3.turn, root3.turn),
            "public A 3",
        )
        .turn;
    pack_talk::writes_room_index(true);
    // Index /index, /by_place and /links at room_backfill.place while keeping /participants absent.
    lab.post(None, lab.to(&[]), "indexed trunk 3");
    let wider_turn_id = id("wider-place-thread-turn");
    let wider_turn = Turn {
        room: room_backfill.id,
        session: root3.session,
        author: agent_b.person.0,
        at: Moment(lab.vault.now()),
        follows: Some(root3.turn),
        thread: Some(root3.turn),
        answers: None,
        addressed_to: Vec::new(),
        once_for: None,
        regenerates: None,
        asks_again: None,
        started_session: None,
        end: End::Complete,
        mark: None,
    };
    let wider_body = turn_body(&wider_turn, String::new(), level::PRIVATE).unwrap();
    lab.enter(Room {
        place: home,
        ..room_backfill
    });
    lab.plant(vec![
        Draft::in_form(
            turn_row_key(room_backfill.id, wider_turn_id),
            TURN,
            home,
            &wider_body,
        )
        .unwrap(),
    ]);
    lab.enter(room_backfill);
    let reply3 = lab
        .post(
            None,
            reply(room_backfill.id, root3.turn, prior3),
            "backfill",
        )
        .turn;
    assert_eq!(stamped_participants(&mut lab, reply3), [agent_a.person.0]);
    let owner = lab.owner;
    assert_public_only_participant_index(
        &mut lab,
        room_backfill,
        root3.turn,
        &[agent_a.person.0, owner],
    );
}
