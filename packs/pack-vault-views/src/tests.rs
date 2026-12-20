//! The pure part (`order.rs`) and the keys of the two kinds. Each property is a rule of an old file, named by its fix.

use crate::body::{THREAD_BYTES, item_key, mark_key};
use crate::forms::{Exception, ItemSort, Mark, ViewItem};
use crate::order::{Line, MarkInForce, PageFill, delivered_to, grouped, hides};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("views.unit_test");

fn id(n: u8) -> Id {
    Id::of(TEST, &[&[n]])
}

fn line(group: u8, item: u8, at: u64, exception: bool) -> Line {
    let item = ViewItem {
        key: RowKey::new(crate::kinds::ACTIVITY_ITEM, vec![group, item]),
        sort: ItemSort::Activity,
        exception: if exception { Exception::Changed } else { Exception::None },
        at: Moment(at),
        mark: None,
        verbs: Vec::new(),
    };
    Line { group: id(group), item }
}

/// A reader's lines in the order of their keys: the lines of one thread stand together.
fn lines() -> impl Strategy<Value = Vec<Line>> {
    proptest::collection::vec((0u8..6, 0u8..8, 0u64..50, any::<bool>()), 0..24).prop_map(|raw| {
        let unique: std::collections::BTreeMap<(u8, u8), (u64, bool)> = raw.into_iter().map(|(g, i, at, ex)| ((g, i), (at, ex))).collect();
        unique.into_iter().map(|((g, i), (at, ex))| line(g, i, at, ex)).collect()
    })
}

/// Read every page from the start with the cursor each page gives: a page is offered the lines past its cursor.
fn walk(lines: &[Line], rows: usize) -> Vec<Vec<Line>> {
    let mut pages = Vec::new();
    let mut after: Option<RowKey> = None;
    loop {
        let mut fill = PageFill::new(rows);
        for line in lines.iter().filter(|l| after.as_ref().is_none_or(|a| &l.item.key > a)) {
            if !fill.offer(line.clone()) {
                break;
            }
        }
        let (page, next) = fill.finish();
        pages.push(page);
        match next {
            Some(n) => after = Some(n),
            None => return pages,
        }
    }
}

proptest! {
    /// Old `list.rs` (`inbox_list`) and `model.rs` (FIX 9873): every line is reached once through the pages, in the
    /// order of the keys, with a cursor that is a position.
    #[test]
    fn every_line_is_reached_once_through_the_pages(lines in lines(), rows in 1usize..5) {
        let read: Vec<Line> = walk(&lines, rows).into_iter().flatten().collect();
        prop_assert_eq!(read, lines);
    }

    /// Old `root_group.rs` (FIX 9871): a thread is served complete, never cut inside, whatever the page's count.
    #[test]
    fn a_thread_is_served_whole_on_one_page(lines in lines(), rows in 1usize..5) {
        for page in walk(&lines, rows) {
            for served in &page {
                let whole = lines.iter().filter(|l| l.group == served.group).count();
                prop_assert_eq!(page.iter().filter(|l| l.group == served.group).count(), whole);
            }
        }
    }

    /// Old `list.rs`: the page's bound counts ROWS, and `next` is given only when a row lies past the page. A page
    /// that is followed by another holds its count of rows or more, and without its last thread it holds fewer.
    #[test]
    fn a_page_counts_rows_and_ends_at_the_first_thread_boundary_at_or_past_its_count(lines in lines(), rows in 1usize..8) {
        let pages = walk(&lines, rows);
        let (last, followed) = pages.split_last().expect("one page at least");
        prop_assert!(pages.len() == 1 || !last.is_empty(), "next is given only when a row lies past the page");
        for page in followed {
            let last_thread = page.last().expect("a page that is followed holds rows").group;
            prop_assert!(page.len() >= rows);
            prop_assert!(page.iter().filter(|l| l.group != last_thread).count() < rows);
        }
    }

    /// The brief: exceptions first in a group; then newest first. The same rows give the same order, whatever the
    /// order they arrive in (the chief's rule 3).
    #[test]
    fn exceptions_stand_first_in_a_group_and_the_order_does_not_hang_on_arrival(lines in lines()) {
        let mut reversed = lines.clone();
        reversed.reverse();
        let a = grouped(lines, true);
        prop_assert_eq!(&a, &grouped(reversed, true));
        for group in &a {
            let firsts: Vec<bool> = group.items.iter().map(|i| i.exception != Exception::None).collect();
            prop_assert!(firsts.windows(2).all(|w| w[0] >= w[1]), "exceptions first: {:?}", firsts);
        }
        let newest: Vec<Moment> = a.iter().map(|g| g.items.iter().map(|i| i.at).max().unwrap()).collect();
        prop_assert!(newest.windows(2).all(|w| w[0] >= w[1]), "groups newest first");
    }

    /// "Later" is compared at each read, no job runs for it; "done" and "later" give way to a newer event on the
    /// item's thread (the thread's newest event against the moment the mark was set).
    #[test]
    fn a_mark_hides_by_its_rule(set in 0u64..100, newest in 0u64..100, now in 0u64..200, until in proptest::option::of(0u64..200)) {
        let m = |mark| MarkInForce { mark, until: until.map(Moment), set_at: Moment(set) };
        let newer = newest > set;
        prop_assert!(!hides(&m(Mark::Seen), Moment(newest), Moment(now)));
        prop_assert!(!hides(&m(Mark::Unmarked), Moment(newest), Moment(now)));
        prop_assert_eq!(hides(&m(Mark::Done), Moment(newest), Moment(now)), !newer);
        prop_assert_eq!(hides(&m(Mark::Later), Moment(newest), Moment(now)), !newer && until.is_none_or(|u| now < u));
    }
}

/// Old `notification.rs`: an item that names no recipient goes to everyone who may read it; one that names people
/// goes to them alone (FIX 14749: the recipient list never becomes "everyone" by losing a name).
#[test]
fn an_item_that_names_nobody_goes_to_every_reader_and_one_that_names_people_to_them_alone() {
    assert!(delivered_to(&[], &id(1)));
    assert!(delivered_to(&[id(1), id(2)], &id(2)));
    assert!(!delivered_to(&[id(1)], &id(2)));
}

/// Old `notification.rs` (`notification_id`), with the place and the row the item is about: the key holds what makes
/// an item THIS item. The same five give the same key; another place, row, producer, word or event gives another;
/// the items about one row stand together under the row's thread.
#[test]
fn an_items_key_holds_its_place_the_row_it_is_about_its_producer_its_word_and_its_event() {
    let (home, away) = (Place::whole_world(id(1)), Place::whole_world(id(2)));
    let about = |n: u8| RowKey::new(Name::new("memory.record"), vec![n]);
    let (word, other_word) = (Name::new("notes.note_written"), Name::new("notes.note_dropped"));
    let key = item_key(&home, &about(1), &id(3), &word, &id(4));
    assert_eq!(key, item_key(&home, &about(1), &id(3), &word, &id(4)), "a replay lands on the same key");
    let others = [
        item_key(&away, &about(1), &id(3), &word, &id(4)),
        item_key(&home, &about(2), &id(3), &word, &id(4)),
        item_key(&home, &about(1), &id(5), &word, &id(4)),
        item_key(&home, &about(1), &id(3), &other_word, &id(4)),
        item_key(&home, &about(1), &id(3), &word, &id(6)),
    ];
    let distinct: std::collections::BTreeSet<&RowKey> = others.iter().chain([&key]).collect();
    assert_eq!(distinct.len(), 6, "each of the five makes another item");
    let same_thread = |k: &RowKey| k.key[..THREAD_BYTES] == key.key[..THREAD_BYTES];
    assert!(same_thread(&others[0]) && same_thread(&others[4]) && !same_thread(&others[1]), "one row, one thread");
}

/// A mark's key hangs on its reader's whole id (the id, then `/`): it goes with the erase of that reader.
#[test]
fn a_marks_key_hangs_on_its_readers_id() {
    let item = RowKey::new(crate::kinds::ACTIVITY_ITEM, vec![1, 2]);
    let key = mark_key(&id(7), &item);
    assert_eq!(key.key[..34], [id(7).to_stored().as_slice(), b"/"].concat()[..]);
    assert_ne!(key, mark_key(&id(8), &item));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 bee66abf8ce4505edb9b12c34f825f71b22f4c4ccd36037ea9046d6ea4a053d0",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
