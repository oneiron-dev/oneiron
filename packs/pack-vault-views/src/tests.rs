//! The declaration and the pure part (`order.rs`). Each property is a rule of an old file, named by its fix.

use crate::declaration;
use crate::forms::{Exception, GroupCursor, ItemSort, Mark, ViewItem};
use crate::order::{Line, MarkInForce, delivered_to, grouped, hides, page};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("views.unit_test");

#[test]
fn the_declaration_pins_the_same_twice() {
    assert_eq!(declaration().pin(), declaration().pin());
}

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

fn lines() -> impl Strategy<Value = Vec<Line>> {
    proptest::collection::vec((0u8..6, 0u8..8, 0u64..50, any::<bool>()), 0..24).prop_map(|raw| {
        let mut seen = std::collections::BTreeSet::new();
        raw.into_iter().filter(|(g, i, _, _)| seen.insert((*g, *i))).map(|(g, i, at, ex)| line(g, i, at, ex)).collect()
    })
}

/// Read every page from the start with the cursor each page gives.
fn walk(lines: Vec<Line>, size: usize) -> Vec<Vec<RowKey>> {
    let mut out = Vec::new();
    let mut after: Option<GroupCursor> = None;
    loop {
        let (groups, next) = page(grouped(lines.clone(), true), after, size);
        out.extend(groups.into_iter().map(|g| g.items.into_iter().map(|i| i.key).collect()));
        match next {
            Some(n) => after = Some(n),
            None => return out,
        }
    }
}

proptest! {
    /// Old `unified.rs` (FIX 3026) and `model.rs` (FIX 9873): every group stays reachable through the pages, once.
    #[test]
    fn every_group_is_reached_once_through_the_pages(lines in lines(), size in 1usize..5) {
        let groups: std::collections::BTreeSet<Id> = lines.iter().map(|l| l.group).collect();
        let pages = walk(lines.clone(), size);
        prop_assert_eq!(pages.len(), groups.len());
        let mut items: Vec<RowKey> = pages.into_iter().flatten().collect();
        items.sort();
        let mut all: Vec<RowKey> = lines.into_iter().map(|l| l.item.key).collect();
        all.sort();
        prop_assert_eq!(items, all);
    }

    /// Old `root_group.rs` (FIX 9871): a group is served complete, never cut inside, whatever the page size.
    #[test]
    fn a_group_is_served_whole_on_one_page(lines in lines(), size in 1usize..5) {
        for served in walk(lines.clone(), size) {
            let group = lines.iter().find(|l| l.item.key == served[0]).map(|l| l.group);
            let whole = lines.iter().filter(|l| Some(l.group) == group).count();
            prop_assert_eq!(served.len(), whole);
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

    /// Old `list.rs`: `next` only when a group lies past the page.
    #[test]
    fn next_is_given_only_when_a_group_lies_past_the_page(lines in lines(), size in 1usize..8) {
        let groups = grouped(lines, false);
        let count = groups.len();
        let (served, next) = page(groups, None, size);
        prop_assert_eq!(next.is_some(), count > size);
        prop_assert_eq!(served.len(), count.min(size));
    }

    /// "Later" is compared at each read, no job runs for it; "done" and "later" give way to a newer event.
    #[test]
    fn a_mark_hides_by_its_rule(set in 0u64..100, item_at in 0u64..100, now in 0u64..200, until in proptest::option::of(0u64..200)) {
        let m = |mark| MarkInForce { mark, until: until.map(Moment), set_at: Moment(set) };
        let newer = item_at > set;
        prop_assert!(!hides(&m(Mark::Seen), Moment(item_at), Moment(now)));
        prop_assert!(!hides(&m(Mark::Unmarked), Moment(item_at), Moment(now)));
        prop_assert_eq!(hides(&m(Mark::Done), Moment(item_at), Moment(now)), !newer);
        prop_assert_eq!(hides(&m(Mark::Later), Moment(item_at), Moment(now)), !newer && until.is_none_or(|u| now < u));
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
