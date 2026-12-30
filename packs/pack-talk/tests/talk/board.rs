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
