//! The entry that fills the context board's port `board.section`: the port is the board's own.

use crate::history::{child_room, reply_to};
use pack_talk::board_section::{FILL, PORT};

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
use core_gate::folded::Folded;
use core_gate::types::{ReadState, Times};
use core_gate::view::{BodyOf, NarrowedView, Reader};
use core_pack_api::CompiledBody;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::replica::CopyState;
use core_pack_api::rows::store::Op;
use core_store::{Change, Store};
use forms_board::{
    BuildArgs, CellValue, Frame, Part, SectionAnswer, SectionRequest, TypedRow, WhoFilter,
};
use pack_context_board::verbs::FRAME_PEEK;
use pack_talk::forms::{Posted, StreamEndArgs, StreamEnded};
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use pack_talk::kinds::ROOM_INDEX;
use pack_talk::verbs::{BOARD_SECTION, READ_ROOM, READ_THREAD, TURN_POST};
use pack_talk::verbs::{STREAM_CANCEL, STREAM_FINISH, TURN_ASK_AGAIN};
use pack_talk::words;
use proofs_host::KEPT_ASIDE;
use std::collections::BTreeSet;
use std::sync::Arc;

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
    let a = lab.say(None, "first topic").turn;
    let b = lab.say(None, "second topic").turn;
    let older = lab.reply(who, b, b, "older");
    let first = lab.reply(who, a, a, "one");
    let last = lab.reply(who, a, first, "two\nlines");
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
    lab.post(None, reply_to(room, a, last), "caught up");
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
    check_addressed_window(&mut lab, who, ask.turn);
    let root = lab.say(None, "topic").turn;
    let mut addressed = reply_to(room, root, root);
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
    lab.post(who, reply_to(room, root, named), "answered");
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

/// The count is kept until a table it was read from changes, and the messages that confirm a closed ask are one. No
/// act changes that table alone, so the vault's rows are put in a store of the test's and read there by the Gate's view.
#[test]
fn a_warm_board_section_sees_a_change_of_the_messages_alone() {
    let mut lab = Lab::open();
    let asker = lab.person("asker");
    let who = Some(asker.key);
    let ask = lab.post(who, lab.to(&[lab.owner]), "a question");
    lab.post(None, lab.answering(&ask, &[asker.person.0]), "an answer");
    let (owner, turn) = (lab.owner, turn_row_key(lab.room.id, ask.turn));
    let message = message_row_key(lab.room.id, ask.turn, ask.messages[0]);

    let core = core_gate::tables::core_decl().unwrap();
    let (store, mut write) = Store::open_in_memory();
    let talk = [pack_talk::declaration()];
    let tables = core_gate::tables::build_tables(&core, &talk, &store.snapshot()).unwrap();
    let tables = Arc::new(tables);
    write.set_kinds(&tables.kinds).unwrap();
    let rows = lab.vault.stored_rows().into_iter();
    let ops = rows.map(|(key, row)| Op::Put { key, row }).collect();
    write
        .apply(Change {
            expects: vec![],
            ops,
        })
        .unwrap();
    lab.vault.reopen();

    let input = proofs_host::frame(raw(&request()));
    lab.steps.next(READ_ROOM, move |call| {
        let section = || -> SectionAnswer {
            let read = ReadState {
                snapshot: store.snapshot(),
                folded: Arc::new(Folded::empty()),
                tables: tables.clone(),
                verbs: Arc::default(),
                copy: CopyState {
                    storage: id("copy"),
                    joined: true,
                },
                machine: id("machine"),
                times: Times {
                    recording: call.cx.at,
                    authority: call.cx.at,
                },
            };
            let reader = Reader::Everything {
                reader: owner,
                at: call.cx.at,
            };
            let view = NarrowedView::new(&read, BodyOf::Pack(pack_talk::PACK), reader, vec![]);
            let body = pack_talk::body();
            let answer = body
                .call(&BOARD_SECTION, call.cx, &view, &input, call.core)
                .unwrap();
            decode(&answer.output)
        };
        for _ in 0..2 {
            assert_eq!(section().total, 0);
        }
        let ops = vec![Op::Delete { key: message }];
        write
            .apply(Change {
                expects: vec![],
                ops,
            })
            .unwrap();
        for _ in 0..2 {
            let now = section();
            assert_eq!(now.total, 1);
            assert_eq!(
                (now.counts[1].label.as_str(), now.counts[1].count),
                ("addressed", 1)
            );
            assert_eq!(now.rows[0].key, turn);
        }
        Ok(core_pack_api::Answer::default())
    });
    done(lab.call(None, READ_ROOM, &()), &READ_ROOM);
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
    let root = lab.say(Some(outside.key), "shared").turn;
    lab.private_thread(private, [member]);
    lab.enter(Room {
        place: private,
        ..room
    });
    let first = lab.reply(Some(member.key), root, root, "inside");
    let last = lab.reply(None, root, first, "private words");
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

fn check_addressed_window(lab: &mut Lab, who: Who, ask: Id) {
    let mut page = request();
    page.layout.folded = true;
    page.layout.who = Some(WhoFilter::Mine);
    let folded: SectionAnswer = fill(lab, who, &page).unwrap();
    assert!(folded.rows.is_empty());
    assert_eq!(folded.total, 1);
    page.layout.keep.push(turn_row_key(lab.room.id, ask));
    page.layout.who = Some(WhoFilter::Actor(lab.owner));
    page.layout.status.push("addressed".into());
    let kept: SectionAnswer = fill(lab, who, &page).unwrap();
    assert_eq!(kept.rows.len(), 1);
    assert_eq!(kept.counts, folded.counts);
    page.layout.status = vec!["unread_threads".into()];
    let filtered: SectionAnswer = fill(lab, who, &page).unwrap();
    assert!(filtered.rows.is_empty());
    page.layout.who = Some(WhoFilter::Group(id("group")));
    assert_eq!(
        fill(lab, who, &page).unwrap_err(),
        pack_talk::words::NOT_BUILT
    );
    page.part = Part::Query;
    let empty: SectionAnswer = fill(lab, who, &page).unwrap();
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
    let mut lab = Lab::open();
    let agent = lab.lead("Agent A");
    let room = lab.room.id;
    pack_talk::writes_room_index(false);
    let old = lab.say(None, "old topic").turn;
    let prior = lab.reply(Some(agent.key), old, old, "earlier");
    let old_head = lab.reply(None, old, prior, "not the newest");
    pack_talk::writes_room_index(true);

    let root = lab.say(None, "topic").turn;
    let first = lab.reply(None, root, root, "first reply");
    let backfilled = lab.reply(None, old, old_head, "back to the old topic");
    assert_eq!(stamped_participants(&mut lab, backfilled), [agent.person.0]);
    let mut head = first;
    for _ in 0..60 {
        head = lab.reply(None, root, head, "another reply");
    }
    let mut addressed = reply_to(room, root, head);
    addressed.addressed = lab.to(&[lab.owner]).addressed;
    let a = lab.post(Some(agent.key), addressed, "for you").turn;
    assert!(stamped_participants(&mut lab, a).is_empty());
    let next = lab.reply(None, root, a, "thanks");
    assert_eq!(stamped_participants(&mut lab, next), [agent.person.0]);
    let b = lab.reply(Some(agent.key), root, next, "more");
    let head = lab.reply(None, root, b, "both stand");
    assert_eq!(stamped_participants(&mut lab, head), [agent.person.0]);

    let prefix = participant_prefix(room, root);
    let rows = lab.rows(&ROOM_INDEX);
    let indexed = |author| {
        rows[&participant_key(room, root, author)]
            .read::<Id>()
            .unwrap()
    };
    assert_eq!(
        rows.keys().filter(|k| k.key.starts_with(&prefix)).count(),
        2
    );
    assert_eq!(indexed(lab.owner), first);
    assert_eq!(indexed(agent.person.0), a);

    lab.vault.erase(&turn_row_key(room, a), lab.room.place);
    let head = lab.reply(None, root, head, "one stands");
    assert_eq!(stamped_participants(&mut lab, head), [agent.person.0]);
    lab.vault.erase(&turn_row_key(room, b), lab.room.place);
    let last = lab.reply(None, root, head, "neither stands");
    assert!(stamped_participants(&mut lab, last).is_empty());
}

fn participants_marker_key(room: Id) -> RowKey {
    under(ROOM_INDEX, room, "/index/participants")
}

fn participant_family_prefix(room: Id) -> Vec<u8> {
    under(ROOM_INDEX, room, "/index/p/").key
}

fn participant_prefix(room: Id, root: Id) -> Vec<u8> {
    let mut prefix = participant_family_prefix(room);
    prefix.extend_from_slice(&root.to_stored());
    prefix
}

fn participant_key(room: Id, root: Id, author: Id) -> RowKey {
    let mut key = participant_prefix(room, root);
    key.extend_from_slice(&author.to_stored());
    RowKey::new(ROOM_INDEX, key)
}

fn assert_no_participant_index(lab: &mut Lab, room: Id) {
    let rows = lab.rows(&ROOM_INDEX);
    let prefix = participant_family_prefix(room);
    assert!(!rows.contains_key(&participants_marker_key(room)));
    assert!(rows.keys().all(|key| !key.key.starts_with(&prefix)));
}

fn assert_public_only_participant_index(lab: &mut Lab, room: Room, root: Id, expected: &[Id]) {
    let rows = lab.rows(&ROOM_INDEX);
    assert_eq!(rows[&participants_marker_key(room.id)].place, room.place);
    let family = participant_family_prefix(room.id);
    let prefix = participant_prefix(room.id, root);
    let mut authors = BTreeSet::new();
    for (key, row) in rows {
        if key.key.starts_with(&family) {
            assert_eq!(row.place, room.place);
        }
        if let Some(id) = key.key.strip_prefix(prefix.as_slice()) {
            authors.insert(Id::from_stored(id).unwrap());
        }
    }
    assert_eq!(authors, expected.iter().copied().collect());
}

#[test]
fn private_replies_continuations_streams_and_retries_never_publish_participants() {
    let (mut lab, [a, b, c]) = child_room("room", ["public", "writer", "private"]);
    let room = lab.room;
    let private = inside(world("home"), "private");
    pack_talk::writes_room_index(false);
    let root = lab.say(None, "topic").turn;
    let prior = lab.reply(Some(a.key), root, root, "public");
    pack_talk::writes_room_index(true);
    lab.say(None, "later trunk");
    assert_no_participant_index(&mut lab, room.id);
    let partial = inside(world("home"), "partial");
    lab.private_thread(partial, [b, c]);
    lab.enter(Room {
        place: partial,
        ..room
    });
    let who = Some(b.key);

    let start = half(reply_to(room.id, root, root), "partial");
    let first: Posted = lab.done(who, TURN_POST, &start);
    assert_no_participant_index(&mut lab, room.id);
    let mut next = placing(room.id, Some(first.turn));
    next.continues = Some(first.turn);
    let outside = turn(next.clone(), "without thread");
    lab.assert_refused(who, TURN_POST, &outside, words::NOT_IN_ROOM);
    assert_no_participant_index(&mut lab, room.id);
    next.thread = Some(root);
    lab.post(who, next, "with thread");
    assert_no_participant_index(&mut lab, room.id);

    lab.enter(room);
    lab.private_thread(private, [b, c]);
    lab.enter(Room {
        place: private,
        ..room
    });
    let first = lab.reply(Some(c.key), root, root, "private prior");
    assert_no_participant_index(&mut lab, room.id);
    let second = lab.reply(who, root, first, "private");
    let participants = stamped_participants(&mut lab, second);
    assert_eq!(
        participants.into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([lab.owner, c.person.0])
    );
    assert_no_participant_index(&mut lab, room.id);

    let stream = lab.begin(who, reply_to(room.id, root, second));
    lab.append(who, stream, "private stream");
    let end = StreamEndArgs { stream };
    lab.assert_refused(who, STREAM_FINISH, &end, words::NOT_IN_ROOM);
    let cancel: StreamEnded = lab.done(who, STREAM_CANCEL, &end);
    assert!(cancel.posted.is_none());
    let args = make_again(room.id, second);
    lab.assert_refused(None, TURN_ASK_AGAIN, &args, words::NOT_IN_ROOM);
    assert_no_participant_index(&mut lab, room.id);

    lab.enter(room);
    let next = lab.reply(None, root, prior, "public follow-up");
    assert_eq!(stamped_participants(&mut lab, next), [a.person.0]);
    let public = [a.person.0, lab.owner];
    assert_public_only_participant_index(&mut lab, room, root, &public);
}

#[test]
fn foreign_place_participant_index_rows_and_marker_are_ignored_on_public_thread_posts() {
    use pack_talk::kept_forms::turn_body;
    use pack_talk::kinds::TURN;

    let mut lab = Lab::open();
    let home = lab.room.place;
    let elsewhere = inside(home, "elsewhere");
    let agent_a = lab.person("Agent A");
    let agent_b = lab.person("Agent B");

    let room_marker = lab.make_room(inside(home, "room-marker"));
    lab.enter(room_marker);
    lab.join(agent_a);
    pack_talk::writes_room_index(false);
    let root1 = lab.say(None, "topic 1").turn;
    let prior1 = lab.reply(Some(agent_a.key), root1, root1, "early A");
    let prior2 = lab.reply(None, root1, prior1, "early owner");
    pack_talk::writes_room_index(true);
    lab.say(None, "indexed trunk 1");
    let marker = Draft::new(
        participants_marker_key(room_marker.id),
        ROOM_INDEX,
        elsewhere,
        b"indexed by participant".to_vec(),
    );
    lab.plant_at(elsewhere, vec![marker]);
    let reply1 = lab.reply(None, root1, prior2, "after foreign marker");
    assert_eq!(stamped_participants(&mut lab, reply1), [agent_a.person.0]);

    let room_row = lab.make_room(inside(home, "room-row"));
    lab.enter(room_row);
    lab.join(agent_a);
    lab.join(agent_b);
    let root2 = lab.say(None, "topic 2").turn;
    let pub_a = lab.reply(Some(agent_a.key), root2, root2, "public A");
    let foreign_key = participant_key(room_row.id, root2, agent_b.person.0);
    let shifted = Draft::new(foreign_key, ROOM_INDEX, elsewhere, raw(&pub_a));
    lab.plant_at(elsewhere, vec![shifted]);
    let args = turn(reply_to(room_row.id, root2, pub_a), "public check");
    let (output, receipt) = done(lab.call(None, TURN_POST, &args), &TURN_POST);
    let posted2: Posted = decode(&output);
    assert_eq!(
        stamped_participants(&mut lab, posted2.turn),
        [agent_a.person.0]
    );
    let served = lab.served(&receipt);
    let mut thread_link_prefix = under(ROOM_INDEX, room_row.id, "/index/t/").key;
    thread_link_prefix.extend_from_slice(&root2.to_stored());
    assert!(
        !served
            .iter()
            .any(|k| k.table == ROOM_INDEX && k.key.starts_with(&thread_link_prefix)),
        "foreign-place PARTICIPANT row must be ignored without a miss walk"
    );

    // The same author still needs a local row. Observe the proposed batch
    // before the Gate sees a conflicting key belonging to another place.
    lab.steps.next(TURN_POST, move |call| {
        let proposal = call.answer()?;
        assert_participant_writes(&proposal.batch, room_row, root2, agent_b.person.0, 1);
        Err(Refusal::new(KEPT_ASIDE, "proposal observed"))
    });
    let own = turn(reply_to(room_row.id, root2, posted2.turn), "B replies");
    lab.assert_refused(Some(agent_b.key), TURN_POST, &own, KEPT_ASIDE);

    let room_backfill = lab.make_room(inside(home, "room-backfill"));
    lab.enter(room_backfill);
    lab.join(agent_a);
    lab.join(agent_b);
    pack_talk::writes_room_index(false);
    let root3 = lab.say(None, "topic 3");
    let prior3 = lab.reply(Some(agent_a.key), root3.turn, root3.turn, "public A 3");
    pack_talk::writes_room_index(true);
    // Index /index, /by_place and /links at room_backfill.place while keeping /participants absent.
    lab.say(None, "indexed trunk 3");
    let wider_turn_id = id("wider-place-thread-turn");
    let mut wider_turn = lab.turn_after(agent_b.person.0, &root3);
    wider_turn.thread = Some(root3.turn);
    let wider_body = turn_body(&wider_turn, String::new(), level::PRIVATE).unwrap();
    let key = turn_row_key(room_backfill.id, wider_turn_id);
    let draft = Draft::in_form(key, TURN, home, &wider_body).unwrap();
    lab.plant_at(home, vec![draft]);
    let reply3 = lab.reply(None, root3.turn, prior3, "backfill");
    assert_eq!(stamped_participants(&mut lab, reply3), [agent_a.person.0]);
    let owner = lab.owner;
    assert_public_only_participant_index(
        &mut lab,
        room_backfill,
        root3.turn,
        &[agent_a.person.0, owner],
    );
}

fn assert_participant_writes(batch: &Batch, room: Room, root: Id, author: Id, expected: usize) {
    use core_pack_api::rows::store::Want;
    let marker = participants_marker_key(room.id);
    let key = participant_key(room.id, root, author);
    let mut n = 0;
    for want in &batch.wants {
        let Want::Put(draft) = want else { continue };
        if draft.key == key || draft.key == marker {
            assert_eq!(draft.place, room.place);
            n += usize::from(draft.key == key);
        }
    }
    assert_eq!(n, expected);
}

fn watch_participant(lab: &Lab, root: Id, author: Id, expected: usize) {
    let room = lab.room;
    lab.steps.next(TURN_POST, move |call| {
        let answer = call.answer()?;
        assert_participant_writes(&answer.batch, room, root, author, expected);
        Ok(answer)
    });
}

#[test]
fn only_completed_public_posts_add_an_author_once() {
    let mut lab = Lab::open();
    let room = lab.room;
    let first = lab.person("prior author");
    let author = lab.person("writer");
    let owner = lab.owner;
    for continued in [false, true] {
        let root = lab.say(None, "topic").turn;
        let a = lab.reply(Some(first.key), root, root, "first");
        let b = lab.reply(None, root, a, "second");
        let who = Some(author.key);
        let mut post = reply_to(room.id, root, b);
        if continued {
            let start = half(post, "partial");
            let part = lab.post_with(who, TURN_POST, &start).turn;
            assert_public_only_participant_index(&mut lab, room, root, &[first.person.0, owner]);
            let before = lab.reply(None, root, part, "before");
            assert_eq!(stamped_participants(&mut lab, before), [first.person.0]);
            post = reply_to(room.id, root, part);
            post.continues = Some(part);
        }
        watch_participant(&lab, root, author.person.0, 1);
        let done = lab.post(who, post, "complete").turn;
        let (turn, other) = if continued {
            (lab.reply(None, root, done, "after"), author.person.0)
        } else {
            (done, owner)
        };
        let seen: BTreeSet<_> = stamped_participants(&mut lab, turn).into_iter().collect();
        assert_eq!(seen, BTreeSet::from([first.person.0, other]));
        assert_public_only_participant_index(
            &mut lab,
            room,
            root,
            &[first.person.0, owner, author.person.0],
        );
        watch_participant(&lab, root, author.person.0, 0);
        lab.post(who, reply_to(room.id, root, done), "same author");
    }
}
