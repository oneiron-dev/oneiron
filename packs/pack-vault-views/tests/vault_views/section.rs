//! The filler of `board.section` through the Gate: the reader's slice as typed rows, called as the board calls.

use crate::*;
use pack_vault_views::forms::{ActorClass, Cell, CellValue, Count, Part, SectionAnswer, SectionLayoutState, SectionRequest, TypedRow, WhoFilter};
use core_pack_api::rows::scope::Moment;

fn request(part: Part) -> SectionRequest {
    SectionRequest { part, message: None, budget_tokens: 1_000, rows_max: 16, after: None, layout: SectionLayoutState::default() }
}

/// The section holds the reader's own items as typed rows keyed by the item (a row the board's view gives through
/// the reader rule), the query part answers none, and a reader the item does not name gets an empty section.
#[test]
fn the_board_section_answers_the_readers_own_items_as_typed_rows_and_nothing_to_a_reader_they_do_not_name() {
    let mut v = vault();
    let owner: Id = v.owner_person().into();
    let about = note(&mut v, "the seed order", home());
    let item = add(&mut v, &add_args(&about, b"e1", "a note was written", vec![owner]), home()).item;

    let answer: SectionAnswer = v.owner(crate::board_caller::ASK, &request(Part::State), home());
    assert_eq!((answer.total, answer.rows.len()), (1, 1));
    assert_eq!(answer.rows[0].key, item);
    assert!(answer.rows[0].cells.iter().any(|c| c.label == "line" && c.value == CellValue::Text("a note was written".into())));
    assert_eq!(answer.counts[0].rows, vec![item], "an unseen item is counted as needing attention");

    let query: SectionAnswer = v.owner(crate::board_caller::ASK, &request(Part::Query), home());
    assert_eq!((query.total, query.rows.len()), (0, 0), "the section rides the state part");

    let ben = v.let_in("Ben", Some(home()));
    let theirs: SectionAnswer = outcome(v.call_as(&ben.key, crate::board_caller::ASK, &request(Part::State), home())).expect("a member asks the board");
    assert_eq!((theirs.total, theirs.rows.len()), (0, 0), "an item that names the owner alone is not in Ben's section");
}

/// The section's bounds: a row quotes at most `views.section.reason_bytes` (160) bytes of its item's line, cut at a
/// character's boundary; the rows a count names stop at `rows_max`; `after` is a position in the section's order,
/// so a key that stands nowhere restarts nothing.
#[test]
fn a_row_of_the_section_quotes_a_bounded_line_a_count_names_bounded_rows_and_after_is_a_position() {
    let mut v = vault();
    let mut items = Vec::new();
    for n in 0..3u8 {
        let about = note(&mut v, &format!("note {n}"), home());
        // 159 bytes, then a character of two bytes: the cut falls before it.
        let line = format!("{}{}", "a".repeat(159), "\u{e9}".repeat(40));
        items.push(add(&mut v, &add_args(&about, &[n], &line, vec![]), home()).item);
    }
    items.sort();
    let two = SectionRequest { rows_max: 2, ..request(Part::State) };
    let answer: SectionAnswer = v.owner(crate::board_caller::ASK, &two, home());
    assert_eq!((answer.total, answer.rows.len(), answer.counts[0].count, answer.counts[0].rows.len()), (3, 2, 3, 2), "the total and the count are whole, the rows bounded");
    assert_eq!(answer.rows.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), items[..2].to_vec(), "the section's order is the keys'");
    let quoted: Vec<&CellValue> = answer.rows[0].cells.iter().filter(|c| c.label == "line").map(|c| &c.value).collect();
    assert_eq!(quoted, vec![&CellValue::Text("a".repeat(159))], "the line is cut at 160 bytes, before the character it would split");

    let rest: SectionAnswer = v.owner(crate::board_caller::ASK, &SectionRequest { after: Some(items[1].clone()), ..request(Part::State) }, home());
    assert_eq!(rest.rows.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), items[2..].to_vec(), "the rows that follow the cursor");
    let past_the_end = RowKey::new(pack_vault_views::kinds::ACTIVITY_ITEM, vec![0xFF; 67]);
    let none: SectionAnswer = v.owner(crate::board_caller::ASK, &SectionRequest { after: Some(past_the_end), ..request(Part::State) }, home());
    assert_eq!((none.total, none.rows.len()), (3, 0), "a cursor that names no standing row is a position: no row lies past it, and the total is the section's");
}

/// One fill counts the reader's WHOLE slice, whatever the key `views.scan_window` says (it sets the rows one read
/// takes, never what is shown): the total and the counts are the section's in every fill, and the board reads on
/// with `after` to every row once.
#[test]
fn a_fill_of_the_section_counts_the_whole_slice_whatever_the_window_and_after_reads_on_to_every_row_once() {
    let mut v = vault();
    let window = v.set(None, pack_vault_views::keys::SCAN_WINDOW, core_pack_api::decls::setting::Value::Int(2));
    settle(&mut v, window, setting_row(pack_vault_views::keys::SCAN_WINDOW));
    let mut items = Vec::new();
    for n in 0..5u8 {
        let about = note(&mut v, &format!("note {n}"), home());
        items.push(add(&mut v, &add_args(&about, &[n], "line", vec![]), home()).item);
    }
    items.sort();
    let (mut read, mut after, mut fills) = (Vec::new(), None, 0);
    loop {
        let answer: SectionAnswer = v.owner(crate::board_caller::ASK, &SectionRequest { rows_max: 2, after: after.clone(), ..request(Part::State) }, home());
        assert_eq!((answer.total, answer.counts[0].count, answer.counts.len()), (5, 5, 2), "every fill counts the five rows of the slice, in windows of two, and no count says the walk was cut");
        if answer.rows.is_empty() {
            break;
        }
        after = answer.rows.last().map(|row| row.key.clone());
        read.extend(answer.rows.into_iter().map(|row| row.key));
        fills += 1;
    }
    assert_eq!((read, fills), (items, 3), "five rows in three fills, each row once, in the order of the keys");
}

/// The INBOX is not empty behind rows its reader is not shown: more than one window (256 rows) of items the
/// reader's view gives and the body passes over (they are addressed to another person) stand first in the order of
/// the keys, and the two items for everyone lie past them. The reader's section holds those two and a total of
/// two; the other person's holds its bounded rows and the total of the whole slice.
#[test]
fn the_inbox_is_not_empty_behind_more_than_a_window_of_items_its_reader_is_not_shown_and_the_total_is_of_the_whole_slice() {
    let mut v = vault();
    let ben = v.let_in("Ben", Some(home()));
    let ben_id: Id = ben.person.into();
    let notes = [note(&mut v, "the seed order", home()), note(&mut v, "the tool list", home())];
    // One item for Ben alone on each thread tells which thread stands first in the order of the keys.
    let probes: Vec<RowKey> = notes.iter().map(|about| add(&mut v, &add_args(about, b"probe", "for Ben alone", vec![ben_id]), home()).item).collect();
    let (first, last) = if probes[0] < probes[1] { (&notes[0], &notes[1]) } else { (&notes[1], &notes[0]) };
    for n in 0..256u16 {
        add(&mut v, &add_args(first, &n.to_be_bytes(), "for Ben alone", vec![ben_id]), home());
    }
    let mut shown: Vec<RowKey> = [b"s1", b"s2"].iter().map(|event| add(&mut v, &add_args(last, *event, "for everyone", vec![]), home()).item).collect();
    shown.sort();

    let owners: SectionAnswer = v.owner(crate::board_caller::ASK, &request(Part::State), home());
    assert_eq!(owners.rows.iter().map(|row| row.key.clone()).collect::<Vec<_>>(), shown, "the two items past 257 rows the reader is not shown");
    assert_eq!((owners.total, owners.counts[0].count, owners.counts.len()), (2, 2, 2), "the total and the count are the reader's whole slice");
    let bens: SectionAnswer = outcome(v.call_as(&ben.key, crate::board_caller::ASK, &request(Part::State), home())).expect("a member asks the board");
    assert_eq!((bens.rows.len(), bens.total, bens.counts[0].count, bens.counts[0].rows.len()), (16, 260, 260, 16), "bounded rows, and the total of a slice of more than one window");
}

/// The port's two forms against the bytes the board's published names give (postcard, the fields in the order
/// written there, an enum's variants numbered from 0 in the order written): one request and one answer, written
/// out here byte by byte from that page, not from this crate's types. The same comparison with the board's own
/// crate is owed when it has landed (`NOTES.md`).
#[test]
fn the_request_and_the_answer_of_the_boards_section_are_the_published_bytes() {
    let key = RowKey::new(Name::new("views.activity_item"), vec![1, 2]);
    // A row key: its table's name (length, text), then its key (length, bytes).
    let key_bytes: Vec<u8> = [&[19u8][..], b"views.activity_item", &[2, 1, 2]].concat();

    let request = SectionRequest {
        part: Part::Query,
        message: Some("hi".into()),
        budget_tokens: 1_200,
        rows_max: 16,
        after: Some(key.clone()),
        layout: SectionLayoutState { folded: true, keep: vec![key.clone()], who: Some(WhoFilter::Class(ActorClass::Agent)), status: vec!["new".into()] },
    };
    let published: Vec<u8> = [
        &[1u8][..],              // 1. part: Query, the second of `Part { State, Query }`
        &[1, 2], b"hi",          // 2. message: Some, two bytes
        &[0xB0, 0x09],           // 3. budget_tokens: 1200
        &[16],                   // 4. rows_max
        &[1], &key_bytes,        // 5. after: Some(key)
        &[1],                    // 6.1 layout.folded
        &[1], &key_bytes,        // 6.2 layout.keep: one key
        &[1, 2, 1],              // 6.3 layout.who: Some, `Class` the third of four, `Agent` the second of three
        &[1, 3], b"new",         // 6.4 layout.status: one token
    ]
    .concat();
    assert_eq!(postcard::to_allocvec(&request).expect("plain data"), published, "the request, byte for byte");
    assert_eq!(postcard::from_bytes::<SectionRequest>(&published).expect("the published request reads"), request);

    let answer = SectionAnswer {
        rows: vec![TypedRow {
            key: key.clone(),
            cells: vec![Cell { label: "at".into(), value: CellValue::At(Moment(7)) }, Cell { label: "line".into(), value: CellValue::Text("x".into()) }],
            verbs: vec![verbs::MARK],
            pinned: false,
        }],
        total: 3,
        counts: vec![Count { label: "new".into(), count: 2, rows: vec![key] }],
    };
    let published: Vec<u8> = [
        &[1u8][..], &key_bytes,  // 1. rows: one typed row; its key
        &[2],                    //    cells: two
        &[2], b"at", &[3, 7],    //    label, then `At` the fourth of `CellValue`, the moment 7
        &[4], b"line", &[0, 1], b"x", // label, then `Text` the first, one byte
        &[1, 10], b"views.mark", //    verbs: one name
        &[0],                    //    pinned: false
        &[3],                    // 2. total
        &[1],                    // 3. counts: one
        &[3], b"new", &[2],      //    label, count
        &[1], &key_bytes,        //    rows: one key
    ]
    .concat();
    assert_eq!(postcard::to_allocvec(&answer).expect("plain data"), published, "the answer, byte for byte");
    assert_eq!(postcard::from_bytes::<SectionAnswer>(&published).expect("the published answer reads"), answer);
}
